//! Calculated columns: a DAX formula evaluated once for each row of its
//! table, in that row's context and with no filter, as Excel's data model
//! computes a calculated column ("Calculated Columns in Power Pivot").
//! `CALCULATE` and measure references in the formula turn the row into
//! filters by context transition.

use std::rc::Rc;

use super::bind::Program;
use super::eval::{Evaluator, RowFrame};
use super::filter::Context;
use super::model::{repeated, CalculatedColumn, Model};
use crate::store::measures::PivotCells;
use crate::types::Value;

/// The values of `column`, one per data row of its table. A formula that
/// does not bind gives its error in every row.
pub(super) fn column_values(model: &Model<'_>, column: &CalculatedColumn) -> Rc<[Value]> {
    let rows = model.table(column.table).rows;
    let mut program = Program::new(model.store().measure_sources());
    let root = match program.bind_column(model, column.table, &column.formula) {
        Ok(root) => root,
        Err(error) => return repeated(Value::Error(error.formula_error()), rows),
    };
    // The pivot path's cell filter, without a cell: one evaluator type
    // serves measures and calculated columns.
    let cell = PivotCells::no_cell(model, column.table);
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
