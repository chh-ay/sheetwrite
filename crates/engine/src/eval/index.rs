//! INDEX: one cell of an area, or with a zero position a whole row or column.
//!
//! A zero row or column selects every row or column of the area, as in
//! Excel, so `SUM(INDEX(A1:B5,0,1))` sums column A. A literal zero makes the
//! call an array expression, which spills in a cell and feeds a range-reading
//! function. A zero that arrives at run time, from a cell, can only give one
//! value, so it works when the selection has one cell and is `#VALUE!`
//! otherwise.

use std::ops::Range;

use crate::calc::Ast;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FormulaError, FormulaResult, Value};

use super::areas::IndexArea;
use super::argument::Reference;
use super::array::static_integer;
use super::lookup::{integer_arg, positive_index};
use super::matrix::{optional_ast, EvalMatrix};
use super::range_view::{ArrayView, RangeView, ValueRows};
use super::{EvalAt, EvalPass};

const ROW_ARG: usize = 1;
const COL_ARG: usize = 2;
const AREA_ARG: usize = 3;
const MIN_ARGS: usize = 2;
const MAX_ARGS: usize = 4;

/// The column argument. With an area number, an empty column argument counts
/// as omitted, as when only the row is given.
fn col_arg(arguments: &[Ast]) -> Option<&Ast> {
    if arguments.len() == MAX_ARGS {
        optional_ast(arguments, COL_ARG)
    } else {
        arguments.get(COL_ARG)
    }
}

/// Whether a literal zero selects a whole row or column, which makes the call
/// an array expression.
pub(super) fn index_selects_whole_axis(arguments: &[Ast]) -> bool {
    static_integer(arguments.get(ROW_ARG)) == Some(0)
        || static_integer(col_arg(arguments)) == Some(0)
}

/// The rows and columns of an area that INDEX selects.
struct Selection {
    rows: Range<usize>,
    columns: Range<usize>,
}

/// The area INDEX reads and the 1-based row and column it selects, where
/// zero is a whole axis.
struct IndexTarget<'a> {
    matrix: ArrayView<'a>,
    row: usize,
    column: usize,
}

impl IndexTarget<'_> {
    /// The cells `row` and `column` select; zero selects every row or column.
    /// `None` when a position is outside the area.
    fn selection(&self) -> Option<Selection> {
        let (rows, columns) = self.matrix.shape();
        let axis = |index: usize, count: usize| match index {
            0 => Some(0..count),
            position if position <= count => Some(position - 1..position),
            _ => None,
        };
        Some(Selection {
            rows: axis(self.row, rows)?,
            columns: axis(self.column, columns)?,
        })
    }
}

/// A non-negative position argument; zero means the whole axis.
#[expect(clippy::map_err_ignore, reason = "negative positions are #VALUE!")]
fn position(value: &Value) -> Result<usize, FormulaError> {
    usize::try_from(integer_arg(value)?).map_err(|_| FormulaError::Value)
}

impl CellStore {
    /// What INDEX reads and selects. A written area is read in place when
    /// one cell is selected; a literal zero position copies the whole area,
    /// as the array result needs it. A one-row or one-column area needs only
    /// one position, and the other axis is its only row or column.
    fn index_target<'a>(
        &'a self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> FormulaResult<IndexTarget<'a>> {
        if !(MIN_ARGS..=MAX_ARGS).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let indexed = self.index_area(
            &arguments[0],
            arguments.get(AREA_ARG),
            EvalAt::new(sheet, depth + 1),
            pass,
        );
        let matrix = match indexed? {
            IndexArea::Range(range) => {
                let view = RangeView::new(self, range, depth + 1)?;
                if index_selects_whole_axis(arguments) {
                    ArrayView::Rows(ValueRows::matrix(view.materialize(pass)?))
                } else {
                    ArrayView::Range(view)
                }
            }
            IndexArea::Expression(area) => ArrayView::Rows(ValueRows::matrix(
                self.eval_matrix_arg(area, sheet, pass, depth + 1)?,
            )),
        };
        let (rows, columns) = matrix.shape();
        let first = position(&self.eval_ast(&arguments[ROW_ARG], sheet, pass, depth + 1))?;

        let (row, column) = match col_arg(arguments) {
            None if rows == 1 => (1, first),
            None if columns == 1 => (first, 1),
            None => return Err(FormulaError::Value),
            Some(column) => (
                first,
                position(&self.eval_ast(column, sheet, pass, depth + 1))?,
            ),
        };
        Ok(IndexTarget {
            matrix,
            row,
            column,
        })
    }

    /// INDEX in a value position: the one selected cell.
    pub(super) fn eval_index(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        let target = match self.index_target(arguments, sheet, pass, depth) {
            Ok(target) => target,
            Err(error) => return Value::Error(error),
        };
        let Some(Selection { rows, columns }) = target.selection() else {
            return Value::Error(FormulaError::Ref);
        };
        if rows.len() != 1 || columns.len() != 1 {
            return Value::Error(FormulaError::Value);
        }

        let value = target.matrix.cell(rows.start, columns.start, pass);
        if let Value::Text(text) = &value {
            if let Err(error) = EvalMatrix::validate_shape(1, 1, 1, text.len()) {
                return Value::Error(error);
            }
        }
        value
    }

    /// INDEX of a reference, `source`: the cells it selects in one of its
    /// areas, counted over the whole written area. A position outside the
    /// area, or an area number past the last, is `#REF!`.
    pub(super) fn index_reference(
        &self,
        arguments: &[Ast],
        source: &Reference,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        if !(MIN_ARGS..=MAX_ARGS).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let area_index = match optional_ast(arguments, AREA_ARG) {
            None => 0,
            Some(area_arg) => {
                positive_index(&self.eval_ast(area_arg, at.sheet, pass, at.depth + 1))?
            }
        };
        let area = source.areas().get(area_index).ok_or(FormulaError::Ref)?;
        let rows = area.row_end - area.row_start + 1;
        let columns = area.col_end - area.col_start + 1;
        let mut position_of =
            |argument: &Ast| position(&self.eval_ast(argument, at.sheet, pass, at.depth + 1));
        let first = position_of(&arguments[ROW_ARG])?;
        let (row, column) = match col_arg(arguments) {
            None if rows == 1 => (1, first),
            None if columns == 1 => (first, 1),
            None => return Err(FormulaError::Value),
            Some(column) => (first, position_of(column)?),
        };
        let axis = |position: usize, start: u32, count: u32| match u32::try_from(position) {
            Ok(0) => Ok((start, start + count - 1)),
            Ok(chosen) if chosen <= count => Ok((start + chosen - 1, start + chosen - 1)),
            _ => Err(FormulaError::Ref),
        };
        let (row_start, row_end) = axis(row, area.row_start, rows)?;
        let (col_start, col_end) = axis(column, area.col_start, columns)?;
        Ok(CellRange::new(
            area.sheet, row_start, col_start, row_end, col_end,
        ))
    }

    /// INDEX as an array expression: every selected cell.
    pub(super) fn eval_index_array(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        let target = self.index_target(arguments, sheet, pass, depth)?;
        let Selection { rows, columns } = target.selection().ok_or(FormulaError::Ref)?;
        let (row_count, col_count) = (rows.len(), columns.len());
        let cells = EvalMatrix::validate_shape(row_count, col_count, 1, 0)?;

        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        for row in rows {
            for column in columns.clone() {
                values.push(target.matrix.cell(row, column, pass));
            }
        }
        Ok(EvalMatrix::new(row_count, col_count, values))
    }
}

#[cfg(test)]
mod tests {
    use crate::store::CellStore;
    use crate::tests::support::string;

    #[test]
    fn scalar_index_does_not_charge_unselected_text_to_its_result_budget() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, 72);
        store.set_string(sheet, 0, 0, "short", 0);
        let long = "x".repeat(1024 * 1024);
        for row in 1..72 {
            store.set_string(sheet, row, 0, &long, 0);
        }
        store.set_formula(sheet, 0, 1, "=INDEX(A1:A72,1)", 0);
        store.recompute(sheet);
        assert_eq!(string(&store, sheet, 0, 1).as_deref(), Some("short"));
    }
}
