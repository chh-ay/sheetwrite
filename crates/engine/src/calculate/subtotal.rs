//! The cells that SUBTOTAL and AGGREGATE leave out of a reference: rows that
//! the sheet's view hides, and cells whose formula calls SUBTOTAL or
//! AGGREGATE, which Excel skips so that a subtotal is not counted twice.

use crate::convert::{excel_integer, u32_from_usize, u64_from_usize};
use crate::formula::Ast;
use crate::formula::Func;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::names::{NameFacts, NameScope};
use crate::store::CellStore;
use crate::value::types::CellRange;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::Value;
use crate::value::types::FORMULA_RECURSION_LIMIT;
use crate::value::types::MAX_FUNCTION_ARGS;
use crate::value::types::RANGE_CELL_LIMIT;

use super::almost_whole::almost_whole;
use super::math::{SubtotalCode, SubtotalFold};
use super::range_view::{CellSink, RangeView};
use super::value::number_from_value;
use super::{EvalAt, EvalPass};
use crate::calculate::formula_slots::FormulaStore;
use crate::sheet::row_visibility::HiddenRowCursor;
use crate::sheet::row_visibility::SkippedRows;
use crate::sheet::SheetData;

/// Looks through the defined names that the formula reads too.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node calls no function"
)]
pub(crate) fn ast_calls_subtotal(ast: &Ast, names: NameScope<'_>) -> bool {
    let calls = move |child: &Ast| ast_calls_subtotal(child, names);
    match ast {
        Ast::Func(Func::Subtotal | Func::Analysis(super::analysis::AGGREGATE_ID), ..) => true,
        Ast::Func(_, arguments, _) => arguments.iter().any(calls),
        Ast::Lambda(definition) => calls(&definition.body),
        Ast::UnknownFunc(call) => {
            let arguments = &call.args;
            arguments.iter().any(calls)
        }
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => calls(left) || calls(right),
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => calls(inner),
        Ast::Chain(chain, _) => chain.operands().any(calls),
        Ast::LetSlot { expression, .. } => calls(expression),
        Ast::DefinedName(used, _) => names.facts(*used).has(NameFacts::CALLS_SUBTOTAL),
        _ => false,
    }
}

/// A skipped cell is read as blank and is not evaluated, so an error there does not reach the
/// result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SkippedCells {
    pub(crate) rows: Option<SkippedRows>,
    pub(crate) nested_subtotals: bool,
}

impl SkippedCells {
    pub(crate) fn hidden_rows(self, sheet: &SheetData) -> HiddenRowCursor {
        self.rows.map_or_else(HiddenRowCursor::default, |rows| {
            sheet.visibility.hidden_rows(rows)
        })
    }

    #[inline(never)]
    pub(crate) fn skips_cell(
        self,
        sheet: &SheetData,
        row: u32,
        column: u32,
        slots: &FormulaStore,
    ) -> bool {
        self.nested_subtotals
            && sheet
                .formulas
                .id((row, column))
                .is_some_and(|id| slots.is_subtotal(id))
    }
}

impl CellSink for SubtotalFold {
    #[inline]
    fn number(&mut self, number: f64) {
        self.push_number(number);
    }

    #[inline]
    fn other(&mut self) {
        self.push_other();
    }

    fn error(&mut self, error: FormulaError) -> Result<(), FormulaError> {
        self.push_error(error)
    }
}

/// The error of a code that isn't one is given once every argument is read.
fn subtotal_code(value: &Value, missing: bool) -> SubtotalCode {
    if missing {
        return Err(FormulaError::Value);
    }
    let number = number_from_value(value)?;
    match excel_integer(almost_whole(number))? {
        code @ 1..=11 => Ok((code, SkippedRows::Filtered)),
        code @ 101..=111 => Ok((code - 100, SkippedRows::Hidden)),
        _ => Err(FormulaError::Value),
    }
}

impl CellStore {
    /// Hidden rows are stepped over run by run, and only formula cells are checked for a nested
    /// SUBTOTAL. Every argument is read in order, so the same error wins as in the function
    /// accumulator. See `eval_func_family` for why families live in out-of-line `*_family`
    /// handlers.
    #[inline(never)]
    pub(super) fn eval_subtotal_family(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let Some((code_arg, references)) = arguments.split_first() else {
            return Value::Error(FormulaError::Value);
        };

        if references.is_empty() || arguments.len() > MAX_FUNCTION_ARGS {
            return Value::Error(FormulaError::Value);
        }

        let first = self.eval_ast(code_arg, sheet, pass, depth + 1);
        if matches!(first, Value::Error(_)) {
            return first;
        }

        let code = subtotal_code(&first, matches!(code_arg, Ast::Missing));
        let (function, rows) = code.unwrap_or((9, SkippedRows::Filtered));
        let mut reader = SubtotalReader {
            store: self,
            skipped: SkippedCells {
                rows: Some(rows),
                nested_subtotals: true,
            },
            fold: SubtotalFold::new(function),
            cells: 0,
        };
        let at = EvalAt::new(sheet, depth + 1);
        for argument in references {
            if let Err(error) = reader.argument(argument, at, pass) {
                return Value::Error(error);
            }
        }
        match code {
            Ok(_) => reader.fold.finish(),
            Err(error) => Value::Error(error),
        }
    }
}

struct SubtotalReader<'a> {
    store: &'a CellStore,
    skipped: SkippedCells,
    fold: SubtotalFold,
    /// These count against the accumulator's limit.
    cells: u64,
}

impl SubtotalReader<'_> {
    fn argument(
        &mut self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<(), FormulaError> {
        let reference = self
            .store
            .eval_argument(argument, at, pass)
            .into_reference()?;
        for &area in reference.areas() {
            self.range(area, pass, at.depth)?;
        }
        Ok(())
    }

    fn range(
        &mut self,
        range: CellRange,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<(), FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let view = RangeView::clipped(self.store, range, depth)?;
        let (rows, columns) = view.shape();
        // A whole sheet can pass `usize` in WASM. That is far above the limit.
        let cells = u64_from_usize(rows.saturating_mul(columns));
        if self.cells.saturating_add(cells) > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }
        self.cells += cells;

        let data = &self.store.sheets[range.sheet];
        let skipped = self.skipped;
        let slots = &self.store.formula_slots;
        let skips_formula = |row: usize, column: usize| {
            skipped.skips_cell(data, u32_from_usize(row), u32_from_usize(column), slots)
        };
        view.scan_visible(
            &mut skipped.hidden_rows(data),
            skips_formula,
            pass,
            &mut self.fold,
        )
    }
}
