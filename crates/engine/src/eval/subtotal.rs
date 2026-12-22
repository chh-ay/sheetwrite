//! The cells that SUBTOTAL and AGGREGATE leave out of a reference: rows that
//! the sheet's view hides, and cells whose formula calls SUBTOTAL or
//! AGGREGATE, which Excel skips so that a subtotal is not counted twice.

use crate::calc::{Ast, Func};
use crate::convert::{excel_integer, u32_from_usize};
use crate::sheet_handle::SheetHandle;
use crate::store::names::{NameFacts, NameScope};
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, Value, FORMULA_RECURSION_LIMIT, MAX_FUNCTION_ARGS,
    RANGE_CELL_LIMIT,
};

use super::math::{SubtotalCode, SubtotalFold};
use super::range_view::{CellSink, RangeView};
use super::value::number_from_value;
use super::{EvalAt, EvalPass};
use crate::formula_slots::FormulaStore;
use crate::row_visibility::{HiddenRowCursor, SkippedRows};
use crate::sheet::SheetData;

/// Whether `ast` calls SUBTOTAL or AGGREGATE anywhere, through the defined
/// names it reads too.
pub(crate) fn ast_calls_subtotal(ast: &Ast, names: NameScope<'_>) -> bool {
    let calls = move |child: &Ast| ast_calls_subtotal(child, names);
    match ast {
        Ast::Func(Func::Subtotal, ..) => true,
        #[cfg(feature = "analysis")]
        Ast::Func(Func::Analysis(super::analysis::AGGREGATE_ID), ..) => true,
        Ast::Func(_, arguments, _) => arguments.iter().any(calls),
        #[cfg(feature = "analysis")]
        Ast::Lambda(definition) => calls(&definition.body),
        Ast::UnknownFunc(call) => {
            let arguments = &call.args;
            arguments.iter().any(calls)
        }
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => calls(left) || calls(right),
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => calls(inner),
        Ast::LetSlot { expression, .. } => calls(expression),
        Ast::DefinedName(id, _) => names.facts(*id).has(NameFacts::CALLS_SUBTOTAL),
        _ => false,
    }
}

/// What a SUBTOTAL or AGGREGATE reference argument leaves out. A skipped
/// cell is read as blank and is not evaluated, so an error there does not
/// reach the result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SkippedCells {
    pub(crate) rows: Option<SkippedRows>,
    pub(crate) nested_subtotals: bool,
}

impl SkippedCells {
    /// The rows of `sheet` this skips, as a cursor for a walk down the rows.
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

/// The function and hidden rows of a SUBTOTAL code, or the error a code that
/// isn't one gives once every argument is read.
fn subtotal_code(value: &Value, missing: bool) -> SubtotalCode {
    if missing {
        return Err(FormulaError::Value);
    }
    let number = number_from_value(value)?;
    match excel_integer(number)? {
        code @ 1..=11 => Ok((code, SkippedRows::Filtered)),
        code @ 101..=111 => Ok((code - 100, SkippedRows::Hidden)),
        _ => Err(FormulaError::Value),
    }
}

impl CellStore {
    /// SUBTOTAL, with its references read in place: hidden rows are stepped
    /// over run by run, and only formula cells are checked for a nested
    /// SUBTOTAL. Every argument is read in order, as the function accumulator
    /// reads it, so the same error wins. See `eval_func_family` for why
    /// families live in out-of-line `*_family` handlers.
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

        // A code that is no function is reported once every argument is read.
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

/// The references of one SUBTOTAL call, read in order.
struct SubtotalReader<'a> {
    store: &'a CellStore,
    skipped: SkippedCells,
    fold: SubtotalFold,
    /// Cells of the call so far, against the accumulator's limit.
    cells: u64,
}

impl SubtotalReader<'_> {
    /// One argument, which must be a reference: an array or a value is
    /// `#VALUE!` (verified in Excel 16.0.20625).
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

    /// One range, with the checks of the accumulator's range read. The rows
    /// and nested subtotals that SUBTOTAL leaves out are not read.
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
        // A product past usize is past the limit too, so saturating is exact.
        let cells = u64::try_from(rows.saturating_mul(columns)).unwrap_or(u64::MAX);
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
