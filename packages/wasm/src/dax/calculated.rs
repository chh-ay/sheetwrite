//! Calculated columns: a DAX formula evaluated once for each row of its
//! table, in that row's context and with no filter, as Excel's data model
//! computes a calculated column ("Calculated Columns in Power Pivot").
//! `CALCULATE` and measure references in the formula turn the row into
//! filters by context transition.

use std::rc::Rc;

use super::bind::Program;
use super::eval::{Evaluator, RowFrame};
use super::filter::{CellFilter, CellIdentity, Context, RowSet};
use super::model::{repeated, Activation, CalculatedColumn, Model, TableIndex};
use crate::types::Value;

/// No pivot cell: a calculated column is computed outside any cell, so no
/// level filters a table.
struct NoCell;

impl CellFilter for NoCell {
    fn all_levels(&self) -> u64 {
        0
    }

    fn levels_of(&self, _removed: impl Fn(super::model::ColumnId) -> bool) -> u64 {
        0
    }

    fn rows(
        &self,
        _table: TableIndex,
        _kept: u64,
        _activation: Activation,
    ) -> Result<Option<RowSet>, crate::types::FormulaError> {
        Ok(None)
    }

    fn identity(&self, _kept: u64) -> CellIdentity {
        CellIdentity { keys: Box::new([]) }
    }

    fn admits_blank_row(&self, _table: TableIndex, _kept: u64, _activation: Activation) -> bool {
        true
    }
}

/// The values of `column`, one per data row of its table. A formula that
/// does not bind gives its error in every row.
pub(super) fn column_values(model: &Model<'_>, column: &CalculatedColumn) -> Rc<[Value]> {
    let rows = model.table(column.table).rows;
    let mut program = Program::new(model.store().measure_sources());
    let root = match program.bind_column(model, column.table, &column.formula) {
        Ok(root) => root,
        Err(error) => return repeated(Value::Error(error.formula_error()), rows),
    };
    let cell = NoCell;
    let context = Context::of_cell(&cell);
    let mut evaluator = Evaluator::new(model, &program, &cell);
    (0..rows)
        .map(|row| {
            evaluator.frames.push(RowFrame::Row {
                table: column.table,
                row,
            });
            let value = evaluator.scalar(root, &context);
            evaluator.frames.pop();
            evaluator.next_cell();
            value
        })
        .collect()
}
