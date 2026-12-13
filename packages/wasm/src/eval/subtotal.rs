//! The cells that SUBTOTAL and AGGREGATE leave out of a reference: rows that
//! the sheet's view hides, and cells whose formula calls SUBTOTAL or
//! AGGREGATE, which Excel skips so that a subtotal is not counted twice.

use crate::sheet_handle::SheetHandle;
use crate::calc::{Ast, Func};
use crate::convert::{excel_integer, u32_from_usize, usize_from_u32};
use crate::store::names::{NameFacts, NameScope};
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, Value, FORMULA_RECURSION_LIMIT, MAX_FUNCTION_ARGS,
    RANGE_CELL_LIMIT,
};

use super::areas::has_areas;
use super::array::ast_produces_array;
use super::math::{SubtotalCode, SubtotalFold};
use super::matrix::{argument_range, range_from_ast};
use super::range_view::{CellSink, RangeView};
use super::value::number_from_value;
use super::EvalPass;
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
        let mut reader = SubtotalReader {
            store: self,
            sheet,
            skipped: SkippedCells {
                rows: Some(SkippedRows::Filtered),
                nested_subtotals: true,
            },
            fold: SubtotalFold::new(9),
            folding: false,
            cells: 0,
        };

        let mut code = Err(FormulaError::Value);
        for (index, argument) in arguments.iter().enumerate() {
            let first = match reader.argument(index, argument, pass, depth) {
                Ok(first) => first,
                Err(error) => return Value::Error(error),
            };
            if index >= MAX_FUNCTION_ARGS {
                return Value::Error(FormulaError::Value);
            }
            if index == 0 {
                code = subtotal_code(&first, matches!(argument, Ast::Missing));
                let (function, rows) = code.unwrap_or((9, SkippedRows::Filtered));
                reader.fold = SubtotalFold::new(function);
                reader.skipped.rows = Some(rows);
                reader.folding = true;
            }
        }

        if arguments.len() < 2 {
            return Value::Error(FormulaError::Value);
        }
        match code {
            Ok(_) => reader.fold.finish(),
            Err(error) => Value::Error(error),
        }
    }
}

/// The arguments of one SUBTOTAL call, read in order.
struct SubtotalReader<'a> {
    store: &'a CellStore,
    sheet: SheetHandle,
    /// What the references after the code leave out.
    skipped: SkippedCells,
    fold: SubtotalFold,
    /// Whether values go into `fold`: every argument after the code.
    folding: bool,
    /// Cells of the call so far, against the accumulator's limit.
    cells: u64,
}

/// A sink that keeps nothing, for the code argument's cells.
struct Discard;

impl CellSink for Discard {
    fn number(&mut self, _number: f64) {}

    fn other(&mut self) {}
}

impl SubtotalReader<'_> {
    /// Argument `index`, read as the function accumulator reads it. Returns
    /// its first value.
    fn argument(
        &mut self,
        index: usize,
        argument: &Ast,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        // A cell after the code is a one-cell reference, so its row can be
        // hidden.
        let names = self.store.name_scope(self.sheet);
        let written = if index > 0 && matches!(argument, Ast::Cell(..) | Ast::AbsCell(..)) {
            range_from_ast(argument, names)
        } else {
            argument_range(argument, names)
        };
        // A LAMBDA's parameter bound to a range is that range, as in Excel.
        #[cfg(feature = "analysis")]
        let reference = written.or_else(|| {
            super::analysis::lambda::parameter_reference(pass.results.call_frame(), argument)
        });
        #[cfg(not(feature = "analysis"))]
        let reference = written;
        if let Some(range) = reference {
            return self.range(range, index > 0, pass, depth + 1);
        }
        if has_areas(argument, names) {
            return self.areas(argument, pass, depth + 1);
        }
        self.value(argument, pass, depth)
    }

    /// One range, with the checks of the accumulator's range read. With
    /// `skips`, the rows and nested subtotals that SUBTOTAL leaves out are
    /// left unread. Returns the first value of the range.
    fn range(
        &mut self,
        range: CellRange,
        skips: bool,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let view = RangeView::clipped(self.store, range, depth)?;
        let (rows, columns) = view.shape();
        // A product past usize is past the limit too, so saturating is exact.
        let cells = u64::try_from(rows.saturating_mul(columns)).unwrap_or(u64::MAX);
        if cells > RANGE_CELL_LIMIT || self.cells.saturating_add(cells) > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }
        self.cells += cells;

        let data = &self.store.sheets[usize_from_u32(range.sheet)];
        let skipped = self.skipped;
        let slots = &self.store.formula_slots;
        let mut hidden = if skips {
            skipped.hidden_rows(data)
        } else {
            HiddenRowCursor::default()
        };
        let skips_formula = |row: usize, column: usize| {
            skips && skipped.skips_cell(data, u32_from_usize(row), u32_from_usize(column), slots)
        };
        if self.folding {
            view.scan_visible(&mut hidden, skips_formula, pass, &mut self.fold)?;
            return Ok(Value::Blank);
        }
        view.scan_visible(&mut hidden, skips_formula, pass, &mut Discard)?;
        Ok(view.cell(0, 0, pass))
    }

    /// A union or 3-D reference, area by area, none of it skipped. Returns
    /// the first value of the first area.
    fn areas(
        &mut self,
        reference: &Ast,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        let mut first = None;
        for area in self
            .store
            .area_ranges(Func::Subtotal, reference, self.sheet, depth)
        {
            let (range, range_depth) = area?;
            let value = self.range(range, false, pass, range_depth)?;
            first.get_or_insert(value);
        }
        if let Some(value) = first {
            return Ok(value);
        }

        // Every sheet of the span is smaller than the range: one blank keeps
        // the argument.
        self.count(1)?;
        Ok(Value::Blank)
    }

    /// An array or one value.
    fn value(
        &mut self,
        argument: &Ast,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Value, FormulaError> {
        if ast_produces_array(argument, pass.shapes(self.store.name_scope(self.sheet))) {
            if let Some(result) =
                self.store
                    .eval_dynamic_array(argument, self.sheet, pass, depth + 1)
            {
                let matrix = result?;
                matrix.validate_copies(2)?;
                self.fold_array(&matrix.values)?;
                return Ok(matrix.values.first().map_or(Value::Blank, Clone::clone));
            }
        }

        let value = self.store.eval_ast(argument, self.sheet, pass, depth + 1);
        if let Value::Error(error) = value {
            return Err(error);
        }
        self.count(1)?;
        if self.folding {
            self.fold.push(&value, false);
        }
        Ok(value)
    }

    /// Counts and folds the values of an array argument, in order; the
    /// first error among them is the result.
    fn fold_array(&mut self, values: &[Value]) -> Result<(), FormulaError> {
        for value in values {
            if let Value::Error(error) = value {
                return Err(*error);
            }
            self.count(1)?;
            if self.folding {
                self.fold.push(value, true);
            }
        }
        Ok(())
    }

    /// `cells` more cells, against the accumulator's limit.
    const fn count(&mut self, cells: u64) -> Result<(), FormulaError> {
        if self.cells.saturating_add(cells) > RANGE_CELL_LIMIT {
            return Err(FormulaError::Num);
        }
        self.cells += cells;
        Ok(())
    }
}
