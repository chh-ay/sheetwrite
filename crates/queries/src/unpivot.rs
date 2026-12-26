//! Unpivot turns the cells of some columns into rows of a name and a value, omitting only nulls.

use sheetwrite_document::query::NewQueryColumn;
use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryUnpivot;

use crate::budget::OutputBudget;
use crate::buffers::{at, at_mut, flat_index, row_index};
use crate::column::{validate_names, Batch, Column, Rows, Value};
use crate::keys::indexes;
use crate::limits::{Diagnostic, Limits};

const UNPIVOT_OUTPUT_COLUMNS: usize = 2;

/// Count expansion before allocation; errors remain mixed values rather than nulls.
pub(crate) fn unpivot(
    source: &Rows<'_>,
    step: &QueryUnpivot,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    let picked = indexes(source, &step.column_ids)?;
    let kept: Vec<u32> = (0..flat_index(source.columns.len())?)
        .filter(|column| !picked.contains(column))
        .collect();

    let mut rows = 0usize;
    for row in 0..source.count {
        for column in &picked {
            if source.value(row_index(*column)?, row)? != Value::Null {
                rows = rows.checked_add(1).ok_or_else(Diagnostic::limit)?;
            }
        }
    }
    limits.shape(rows, kept.len() + UNPIVOT_OUTPUT_COLUMNS)?;

    let mut columns: Vec<Column> = kept
        .iter()
        .map(|index| {
            Ok(Column::new(
                at(source.columns, row_index(*index)?)?.spec.clone(),
            ))
        })
        .collect::<Result<_, Diagnostic>>()?;
    columns.push(new_column(&step.name_column, QueryColumnType::Text));
    columns.push(new_column(&step.value_column, QueryColumnType::Mixed));
    validate_names(&columns)?;

    let mut budget = OutputBudget::new(limits);
    for row in 0..source.count {
        for picked_column in &picked {
            let cell = source.value(row_index(*picked_column)?, row)?;
            if cell == Value::Null {
                continue;
            }

            for (output, kept_column) in kept.iter().enumerate() {
                budget.push(
                    at_mut(&mut columns, output)?,
                    source.value(row_index(*kept_column)?, row)?,
                )?;
            }
            budget.push(
                at_mut(&mut columns, kept.len())?,
                Value::Text(at(source.columns, row_index(*picked_column)?)?.name()),
            )?;
            budget.push(at_mut(&mut columns, kept.len() + 1)?, cell)?;
        }
    }

    Batch::new(columns, rows, limits)
}

fn new_column(column: &NewQueryColumn, column_type: QueryColumnType) -> Column {
    Column::new(QueryColumn {
        id: column.id.clone(),
        name: column.name.clone(),
        column_type,
    })
}
