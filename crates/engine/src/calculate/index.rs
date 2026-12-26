//! INDEX: one cell of an area, or with a zero position a whole row or column, as in Excel, so
//! `SUM(INDEX(A1:B5,0,1))` sums column A. A position written as zero, or left empty, makes the call
//! an array expression. A zero that arrives at run time, from a cell, can only give one value, so
//! it works when the selection has one cell and is `#VALUE!` otherwise.

use std::ops::Range;

use crate::formula::Ast;
use crate::formula::Func;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::value::types::CellRange;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::FormulaResult;
use crate::value::types::Value;

use super::almost_whole::{almost_whole, position_from};
use super::areas::IndexArea;
use super::argument::Reference;
use super::array::static_integer;
use super::matrix::{optional_ast, EvalMatrix};
use super::range_view::{RangeView, ValueRows};
use super::value::number_from_text;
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

pub(super) fn index_selects_whole_axis(arguments: &[Ast]) -> bool {
    let is_whole = |position: Option<&Ast>| match position {
        Some(Ast::Missing | Ast::Bool(false)) => true,
        Some(Ast::Str(text)) => {
            number_from_text(text).is_ok_and(|number| almost_whole(number) == 0.0)
        }
        _ => static_integer(position) == Some(0),
    };

    is_whole(arguments.get(ROW_ARG))
        || is_whole(col_arg(arguments))
        || matches!(arguments, [area, _] if is_computed_table(area))
}

/// Whether `area` is no reference and is known to have several rows and
/// columns. One position then selects a whole row: `INDEX({1,2;3,4},2)` is
/// {3,4}, while of a reference it is `#REF!`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "any other expression may be a reference or one line"
)]
fn is_computed_table(area: &Ast) -> bool {
    match area {
        Ast::Array(table) => table.rows() > 1 && table.columns() > 1,
        Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::Chain(..) => area.any_child(&mut is_table),
        Ast::Func(Func::Sort | Func::Filter | Func::Unique, arguments, _) => {
            arguments.first().is_some_and(is_table)
        }
        _ => false,
    }
}

fn is_table(area: &Ast) -> bool {
    if let Ast::Range(row_start, col_start, row_end, col_end, _)
    | Ast::AbsRange(_, row_start, col_start, row_end, col_end, _) = area
    {
        row_start != row_end && col_start != col_end
    } else {
        is_computed_table(area)
    }
}

struct Selection {
    rows: Range<usize>,
    columns: Range<usize>,
}

/// The 1-based row and column; zero is a whole axis.
struct IndexTarget {
    array: ValueRows,
    row: usize,
    column: usize,
}

impl IndexTarget {
    /// Returns `None` when a position is outside the array.
    fn selection(&self) -> Option<Selection> {
        let (rows, columns) = self.array.shape();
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

    fn value(&self, row: usize, column: usize) -> Value {
        self.array
            .value(row, column)
            .unwrap_or(Value::Error(FormulaError::Ref))
    }
}

/// Zero means the whole axis.
fn position(value: &Value) -> Result<usize, FormulaError> {
    usize::try_from(position_from(value)?).map_err(|_| FormulaError::Value)
}

pub(super) fn area_index(value: &Value) -> Result<usize, FormulaError> {
    position(value)?.checked_sub(1).ok_or(FormulaError::Value)
}

impl CellStore {
    fn called_area<'a>(
        &self,
        arguments: &'a [Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<IndexArea<'a>> {
        let has_area = !matches!(arguments.first(), None | Some(Ast::Missing));
        if !has_area || !(MIN_ARGS..=MAX_ARGS).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }

        self.index_area(&arguments[0], arguments.get(AREA_ARG), at.deeper(), pass)
    }

    /// A one-row or one-column array needs only one position; the other axis is its only row or
    /// column.
    fn index_target(
        &self,
        area: &Ast,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<IndexTarget> {
        // Left empty it is no area: `=INDEX(,1)` is `#VALUE!`.
        if matches!(area, Ast::Missing) {
            return Err(FormulaError::Value);
        }

        let EvalAt { sheet, depth } = at;
        let array = self.eval_rows_arg(area, sheet, pass, depth + 1)?;
        let (rows, columns) = array.shape();
        let first = position(&self.eval_ast(&arguments[ROW_ARG], sheet, pass, depth + 1))?;

        let (row, column) = match col_arg(arguments) {
            None if rows == 1 => (1, first),
            None if columns == 1 => (first, 1),
            None if is_computed_table(&arguments[0]) => (first, 0),
            None => return Err(FormulaError::Ref),
            Some(column) => (
                first,
                position(&self.eval_ast(column, sheet, pass, depth + 1))?,
            ),
        };
        Ok(IndexTarget { array, row, column })
    }

    pub(super) fn eval_index(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> EvalResult {
        self.first_selected(arguments, EvalAt::new(sheet, depth), pass, true)
            .unwrap_or_else(Value::Error)
    }

    pub(super) fn eval_index_element(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        self.first_selected(arguments, at, pass, false)
            .unwrap_or_else(Value::Error)
    }

    /// Gives `#VALUE!` when `only_one` is set and several are selected.
    fn first_selected(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        only_one: bool,
    ) -> FormulaResult<Value> {
        let indexed = self.called_area(arguments, at, pass)?;
        let value = match indexed {
            IndexArea::Range(area) => {
                let selected = self.selected_range(area, arguments, at, pass)?;
                let is_one = selected.row_start == selected.row_end
                    && selected.col_start == selected.col_end;
                if only_one && !is_one {
                    return Err(FormulaError::Value);
                }

                RangeView::clipped(self, selected, at.depth + 1)?.cell(0, 0, pass)
            }
            IndexArea::Expression(area) => {
                let target = self.index_target(area, arguments, at, pass)?;
                let Selection { rows, columns } = target.selection().ok_or(FormulaError::Ref)?;
                if only_one && (rows.len(), columns.len()) != (1, 1) {
                    return Err(FormulaError::Value);
                }

                target.value(rows.start, columns.start)
            }
        };
        if let Value::Text(text) = &value {
            EvalMatrix::validate_shape(1, 1, 1, text.len())?;
        }

        Ok(value)
    }

    /// INDEX of a reference: positions count over the whole written area.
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

        let chosen = match arguments.get(AREA_ARG) {
            None => 0,
            Some(area_arg) => area_index(&self.eval_ast(area_arg, at.sheet, pass, at.depth + 1))?,
        };
        let area = *source.areas().get(chosen).ok_or(FormulaError::Ref)?;
        self.selected_range(area, arguments, at, pass)
    }

    fn selected_range(
        &self,
        area: CellRange,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<CellRange> {
        let rows = area.row_end - area.row_start + 1;
        let columns = area.col_end - area.col_start + 1;
        let mut position_of =
            |argument: &Ast| position(&self.eval_ast(argument, at.sheet, pass, at.depth + 1));
        let first = position_of(&arguments[ROW_ARG])?;
        let (row, column) = match col_arg(arguments) {
            None if rows == 1 => (1, first),
            None if columns == 1 => (first, 1),
            None => return Err(FormulaError::Ref),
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

    pub(super) fn eval_index_array(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        let at = EvalAt::new(sheet, depth);
        let indexed = self.called_area(arguments, at, pass)?;
        let computed = match indexed {
            IndexArea::Range(area) => {
                let selected = self.selected_range(area, arguments, at, pass)?;
                return self.eval_range_matrix(selected, pass, depth + 1);
            }
            IndexArea::Expression(area) => area,
        };

        let target = self.index_target(computed, arguments, at, pass)?;
        let Selection { rows, columns } = target.selection().ok_or(FormulaError::Ref)?;
        let (row_count, col_count) = (rows.len(), columns.len());
        let cells = EvalMatrix::validate_shape(row_count, col_count, 1, 0)?;

        let mut values = Vec::new();
        values.try_reserve_exact(cells)?;
        for row in rows {
            for column in columns.clone() {
                values.push(target.value(row, column));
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
