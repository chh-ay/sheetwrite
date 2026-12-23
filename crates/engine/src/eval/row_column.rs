//! ROW and COLUMN: the number of a cell's row or column, or the list of them
//! for a reference to several cells.

use crate::calc::{Ast, SHEET_COLS, SHEET_ROWS};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, Value};

use super::matrix::{range_from_ast, EvalMatrix};
use super::place::{current_formula_origin, placed_cell};
use super::shape::{Extent, SizeBound};
use super::{EvalAt, EvalPass};

/// The rows, or the columns, that one call lists.
#[derive(Clone, Copy)]
struct Span {
    is_row: bool,
    first: u32,
    last: u32,
}

/// Whether ROW or COLUMN of a reference with this many rows or columns gives a
/// list. `ROW(A:A)` gives only the first number: `A:A` is read up to the sheet's
/// last row, so a list of 1,048,576 rows wouldn't match it.
pub(super) const fn lists_coordinates(is_row: bool, extent: Extent) -> bool {
    let (count, whole) = if is_row {
        (extent.rows, usize_from_u32(SHEET_ROWS))
    } else {
        (extent.columns, usize_from_u32(SHEET_COLS))
    };
    count > 1 && count < whole
}

impl Span {
    const fn of(is_row: bool, range: CellRange) -> Self {
        let written = Extent {
            rows: usize_from_u32(range.row_end - range.row_start) + 1,
            columns: usize_from_u32(range.col_end - range.col_start) + 1,
        };
        let (first, end) = if is_row {
            (range.row_start, range.row_end)
        } else {
            (range.col_start, range.col_end)
        };
        let last = if lists_coordinates(is_row, written) {
            end
        } else {
            first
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
        if self.sheets.get(range.sheet.index()).is_none() {
            return Err(FormulaError::Ref);
        }

        let span = Span::of(is_row, range);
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
            SizeBound::exactly(rows, columns)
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
}
