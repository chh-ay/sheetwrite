//! Grouping sorts flat row ids and folds adjacent equal-key runs without hashing.

use std::cmp::Ordering;

use sheetwrite_document::address::ColumnId;
use sheetwrite_document::query::{
    QueryAggregate, QueryColumn, QueryColumnType, QueryGrouping, QuerySummary,
};

use crate::budget::OutputBudget;
use crate::buffers::{at, at_mut, flat_index, row_index};
use crate::column::{compare, validate_names, Batch, Column, Value};
use crate::keys::{compare_keys, indexes, sorted_rows};
use crate::limits::{Diagnostic, Limits};

/// Null keys form one group. Every summary but the count of rows skips nulls, and an error in
/// its column makes the result that error. Without a value, a sum or an average is null.
pub(crate) fn group(
    batch: &Batch,
    grouping: &QueryGrouping,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    let aggregates = grouping.aggregates.as_slice();
    let keys = indexes(batch, &grouping.key_column_ids)?;
    let sources: Vec<Option<usize>> = aggregates
        .iter()
        .map(|aggregate| source_column(batch, &aggregate.summary))
        .collect::<Result<_, _>>()?;
    let mut columns = output_columns(batch, &keys, aggregates, &sources)?;

    // The null rules follow M:
    // https://learn.microsoft.com/powerquery-m/table-group
    // https://learn.microsoft.com/powerquery-m/list-sum
    let sorted = sorted_rows(batch, &keys)?;
    let mut start = 0;
    let mut groups = 0;
    let mut budget = OutputBudget::new(limits);

    while start < sorted.len() {
        let mut end = start + 1;
        while end < sorted.len()
            && compare_keys(
                batch,
                batch,
                &keys,
                &keys,
                *at(&sorted, start)?,
                *at(&sorted, end)?,
            )? == Ordering::Equal
        {
            end += 1;
        }

        groups += 1;
        limits.shape(groups, columns.len())?;
        for (output, source) in keys.iter().enumerate() {
            budget.push(
                at_mut(&mut columns, output)?,
                batch.value(row_index(*source)?, row_index(*at(&sorted, start)?)?)?,
            )?;
        }

        for (index, aggregate) in aggregates.iter().enumerate() {
            let rows = sorted
                .get(start..end)
                .ok_or_else(|| Diagnostic::new("shape"))?;
            let value = match *at(&sources, index)? {
                None => Value::Number(f64::from(flat_index(rows.len())?)),
                Some(column) => fold(batch, rows, &aggregate.summary, column)?,
            };
            budget.push(at_mut(&mut columns, keys.len() + index)?, value)?;
        }

        start = end;
    }

    Batch::new(columns, groups, limits)
}

/// `None` for the count of rows, which reads no column.
const fn summarized(summary: &QuerySummary) -> Option<&ColumnId> {
    match summary {
        QuerySummary::RowCount(_) => None,
        QuerySummary::ValueCount(id)
        | QuerySummary::Sum(id)
        | QuerySummary::Average(id)
        | QuerySummary::Min(id)
        | QuerySummary::Max(id) => Some(id),
    }
}

fn source_column(batch: &Batch, summary: &QuerySummary) -> Result<Option<usize>, Diagnostic> {
    summarized(summary)
        .map(|id| batch.column_index(id))
        .transpose()
}

fn output_columns(
    batch: &Batch,
    keys: &[u32],
    aggregates: &[QueryAggregate],
    sources: &[Option<usize>],
) -> Result<Vec<Column>, Diagnostic> {
    let mut columns: Vec<Column> = keys
        .iter()
        .map(|index| {
            Ok(Column::new(
                at(&batch.columns, row_index(*index)?)?.spec.clone(),
            ))
        })
        .collect::<Result<_, Diagnostic>>()?;

    for (aggregate, source) in aggregates.iter().zip(sources) {
        let source_type = source
            .map(|index| at(&batch.columns, index).map(Column::column_type))
            .transpose()?;
        let column_type = match (&aggregate.summary, source_type) {
            (QuerySummary::Min(_) | QuerySummary::Max(_), Some(own)) => own,
            (QuerySummary::Sum(_) | QuerySummary::Average(_), Some(own))
                if own != QueryColumnType::Number =>
            {
                return Err(Diagnostic::new("type"));
            }
            _ => QueryColumnType::Number,
        };

        columns.push(Column::new(QueryColumn {
            id: aggregate.id.clone(),
            name: aggregate.name.clone(),
            column_type,
        }));
    }

    validate_names(&columns)?;

    Ok(columns)
}

fn fold<'a>(
    batch: &'a Batch,
    rows: &[u32],
    summary: &QuerySummary,
    column: usize,
) -> Result<Value<'a>, Diagnostic> {
    let mut count = 0u32;
    let mut sum = 0.0;
    let mut selected = Value::Null;

    for row in rows {
        let value = batch.value(column, row_index(*row)?)?;
        match value {
            Value::Null => continue,
            Value::Error(_) => return Ok(value),
            Value::Number(_)
            | Value::Logical(_)
            | Value::Text(_)
            | Value::Date(_)
            | Value::DateTime(_) => count += 1,
        }

        match summary {
            QuerySummary::Sum(_) | QuerySummary::Average(_) => {
                if let Value::Number(number) = value {
                    sum += number;
                }
            }
            QuerySummary::Min(_) => {
                if selected == Value::Null || compare(value, selected) == Ordering::Less {
                    selected = value;
                }
            }
            QuerySummary::Max(_) => {
                if selected == Value::Null || compare(value, selected) == Ordering::Greater {
                    selected = value;
                }
            }
            QuerySummary::ValueCount(_) | QuerySummary::RowCount(_) => {}
        }
    }

    Ok(match summary {
        QuerySummary::ValueCount(_) | QuerySummary::RowCount(_) => Value::Number(f64::from(count)),
        QuerySummary::Sum(_) if count > 0 => Value::Number(sum),
        QuerySummary::Average(_) if count > 0 => Value::Number(sum / f64::from(count)),
        QuerySummary::Sum(_)
        | QuerySummary::Average(_)
        | QuerySummary::Min(_)
        | QuerySummary::Max(_) => selected,
    })
}
