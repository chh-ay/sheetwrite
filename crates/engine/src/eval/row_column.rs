//! ROW and COLUMN: the number of a cell's row or column, or the list of them
//! for a reference to several cells.

use crate::calc::Ast;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, Value};

use super::info::position_argument;
use super::matrix::{range_from_ast, EvalMatrix};
use super::place::{current_formula_origin, placed_cell};
use super::shape::{Extent, SizeBound};
use super::{EvalAt, EvalPass};

/// The rows, or the columns, that one call lists.
#[derive(Clone, Copy, PartialEq)]
struct Span {
    is_row: bool,
    first: u32,
    last: u32,
}

impl Span {
    const fn of(is_row: bool, range: CellRange) -> Self {
        let (first, last) = if is_row {
            (range.row_start, range.row_end)
        } else {
            (range.col_start, range.col_end)
        };
        Self {
            is_row,
            first,
            last,
        }
    }

    const fn extent(self) -> Extent {
        let count = usize_from_u32(self.last - self.first) + 1;
        let (rows, columns) = if self.is_row { (count, 1) } else { (1, count) };
        Extent { rows, columns }
    }
}

impl CellStore {
    /// ROW or COLUMN([reference]) as one value: the 1-based row or column of
    /// the reference's first cell, or of the formula's own cell.
    pub(super) fn eval_coordinate(
        &self,
        is_row: bool,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let (row, column) = match arguments {
            [] => current_formula_origin().ok_or(FormulaError::Value)?,
            &[Ast::Cell(row, column, flags)] => placed_cell(row, column, flags),
            [argument] => {
                let range = self.position_range(argument, at, pass)?;
                (range.row_start, range.col_start)
            }
            _ => return Err(FormulaError::Value),
        };

        let coordinate = if is_row { row } else { column };
        Ok(Value::number(f64::from(coordinate) + 1.0))
    }

    /// ROW or COLUMN of a reference to several cells: a column with the number
    /// of each row, or a row with the number of each column. Out of line, so
    /// the evaluator it is called from needs no more stack.
    #[inline(never)]
    pub(super) fn coordinate_matrix(
        &self,
        is_row: bool,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let [argument] = arguments else {
            return Err(FormulaError::Value);
        };

        let range = self.position_range(argument, at, pass)?;
        let span = self.paired_span(Span::of(is_row, range), at.sheet);
        let Extent { rows, columns } = span.extent();
        EvalMatrix::validate_shape(rows, columns, 1, 0)?;

        let numbers = (span.first..=span.last).map(|index| Value::number(f64::from(index) + 1.0));
        Ok(EvalMatrix::new(rows, columns, numbers.collect()))
    }

    /// The extent of [`Self::coordinate_matrix`] when the reference is written.
    pub(super) fn coordinates_bound(
        &self,
        is_row: bool,
        reference: &Ast,
        sheet: SheetHandle,
    ) -> SizeBound {
        range_from_ast(reference, self.name_scope(sheet)).map_or(SizeBound::UNKNOWN, |range| {
            let Extent { rows, columns } = Span::of(is_row, range).extent();
            SizeBound::exactly(rows, columns).or_smaller()
        })
    }

    /// The one area whose position ROW or COLUMN gives.
    #[inline]
    fn position_range(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        // Asked first: most calls name their reference.
        range_from_ast(argument, self.name_scope(at.sheet))
            .map_or_else(|| self.returned_range(argument, at, pass), Ok)
    }

    /// [`Self::position_range`] of an argument that isn't a written reference.
    #[inline(never)]
    fn returned_range(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CellRange, FormulaError> {
        // An uncalled LAMBDA is no reference; as a value it is #CALC!.
        if matches!(argument, Ast::Lambda(_)) {
            return Err(FormulaError::Value);
        }

        let reference = self
            .eval_argument(argument, at.deeper(), pass)
            .into_reference()?;

        // A union is #REF! here (verified in Excel 16.0.20625).
        match reference.areas() {
            &[range] => Ok(range),
            _ => Err(FormulaError::Ref),
        }
    }

    /// `span`, ended where the values of the same rows or columns end when the
    /// formula reads those too. Reading `A1:A1000` stops at the sheet's last
    /// row, and `(A1:A1000=4)*ROW(A1:A1000)` pairs the two lists. Alone, ROW
    /// lists every row: `SUM(ROW(1:365))` counts to 365 on any sheet.
    fn paired_span(&self, span: Span, sheet: SheetHandle) -> Span {
        let values_end = current_formula_origin()
            .and_then(|(row, column)| {
                let key = crate::types::cell_key(usize_from_u32(row), usize_from_u32(column))?;
                let entry = self.sheets[sheet].formulas.get(key, &self.formula_slots)?;
                sheet_read_over(entry.ast.as_ref()?, span, self.name_scope(sheet))
            })
            .map(|read| {
                let cells = &self.sheets[read].cells;
                if span.is_row {
                    cells.row_count()
                } else {
                    cells.n_cols()
                }
            })
            .and_then(|count| u32::try_from(count).ok()?.checked_sub(1));

        Span {
            last: values_end.map_or(span.last, |end| span.last.min(end).max(span.first)),
            ..span
        }
    }
}

/// The sheet on which `ast` reads the values of exactly the rows or columns of
/// `span`. An argument that a function reads only as a position doesn't count.
fn sheet_read_over(ast: &Ast, span: Span, names: NameScope<'_>) -> Option<SheetHandle> {
    if let Some(range) = range_from_ast(ast, names) {
        return (Span::of(span.is_row, range) == span).then_some(range.sheet);
    }

    if let Ast::Func(func, arguments, _) = ast {
        let position = position_argument(*func, arguments);
        return arguments
            .iter()
            .enumerate()
            .filter(|&(index, _)| Some(index) != position)
            .find_map(|(_, argument)| sheet_read_over(argument, span, names));
    }

    let mut found = None;
    ast.any_child(&mut |child| {
        found = sheet_read_over(child, span, names);
        found.is_some()
    });
    found
}
