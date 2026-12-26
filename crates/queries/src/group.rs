//! Grouping sorts flat row ids and folds adjacent equal-key runs without hashing.

use std::cmp::Ordering;

use sheetwrite_document::address::ColumnId;
use sheetwrite_document::query::QueryAggregate;
use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryGrouping;
use sheetwrite_document::query::QuerySummary;

use crate::budget::OutputBudget;
use crate::buffers::{at, at_mut, flat_index, row_index};
use crate::column::{compare, validate_names, Batch, Column, Rows, Value};
use crate::keys::{compare_keys, indexes, sorted_rows};
use crate::limits::{Diagnostic, Limits};

/// Null keys form one group. Every summary but the count of rows skips nulls, and an error in
/// its column makes the result that error. Without a value, a sum or an average is null.
pub(crate) fn group(
    source: &Rows<'_>,
    grouping: &QueryGrouping,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    let keys = indexes(source, &grouping.key_column_ids)?;
    let summaries: Vec<Summary> = grouping
        .aggregates
        .as_slice()
        .iter()
        .map(|aggregate| Summary::of(source, &aggregate.summary))
        .collect::<Result<_, _>>()?;
    let mut columns = output_columns(source, &keys, grouping.aggregates.as_slice(), &summaries)?;

    // The null rules follow M:
    // https://learn.microsoft.com/powerquery-m/table-group
    // https://learn.microsoft.com/powerquery-m/list-sum
    let sorted = sorted_rows(source, &keys)?;
    let mut start = 0;
    let mut groups = 0;
    let mut budget = OutputBudget::new(limits);

    while start < sorted.len() {
        let mut end = start + 1;
        while end < sorted.len()
            && compare_keys(
                source,
                source,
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
        for (output, key) in keys.iter().enumerate() {
            budget.push(
                at_mut(&mut columns, output)?,
                source.value(row_index(*key)?, row_index(*at(&sorted, start)?)?)?,
            )?;
        }

        let rows = sorted
            .get(start..end)
            .ok_or_else(|| Diagnostic::new("shape"))?;
        for (index, summary) in summaries.iter().enumerate() {
            let value = match *summary {
                Summary::RowCount => Value::Number(f64::from(flat_index(rows.len())?)),
                Summary::Of { column, fold } => folded(source, rows, column, fold)?,
            };
            budget.push(at_mut(&mut columns, keys.len() + index)?, value)?;
        }

        start = end;
    }

    Batch::new(columns, groups, limits)
}

#[derive(Clone, Copy)]
enum Fold {
    Count,
    Sum,
    Average,
    Min,
    Max,
}

/// A summary that knows the place of its column.
#[derive(Clone, Copy)]
enum Summary {
    RowCount,
    Of { column: usize, fold: Fold },
}

impl Summary {
    fn of(source: &Rows<'_>, summary: &QuerySummary) -> Result<Self, Diagnostic> {
        let of_column = |id: &ColumnId, fold| {
            source
                .column_index(id)
                .map(|column| Self::Of { column, fold })
        };

        match summary {
            QuerySummary::RowCount(_) => Ok(Self::RowCount),
            QuerySummary::ValueCount(id) => of_column(id, Fold::Count),
            QuerySummary::Sum(id) => of_column(id, Fold::Sum),
            QuerySummary::Average(id) => of_column(id, Fold::Average),
            QuerySummary::Min(id) => of_column(id, Fold::Min),
            QuerySummary::Max(id) => of_column(id, Fold::Max),
        }
    }

    fn result_type(self, source: &Rows<'_>) -> Result<QueryColumnType, Diagnostic> {
        let Self::Of { column, fold } = self else {
            return Ok(QueryColumnType::Number);
        };

        let own = at(source.columns, column)?.column_type();
        match fold {
            Fold::Count => Ok(QueryColumnType::Number),
            Fold::Sum | Fold::Average if own != QueryColumnType::Number => {
                Err(Diagnostic::new("type"))
            }
            Fold::Sum | Fold::Average | Fold::Min | Fold::Max => Ok(own),
        }
    }
}

fn output_columns(
    source: &Rows<'_>,
    keys: &[u32],
    aggregates: &[QueryAggregate],
    summaries: &[Summary],
) -> Result<Vec<Column>, Diagnostic> {
    let mut columns: Vec<Column> = keys
        .iter()
        .map(|index| {
            Ok(Column::new(
                at(source.columns, row_index(*index)?)?.spec.clone(),
            ))
        })
        .collect::<Result<_, Diagnostic>>()?;

    for (aggregate, summary) in aggregates.iter().zip(summaries) {
        columns.push(Column::new(QueryColumn {
            id: aggregate.id.clone(),
            name: aggregate.name.clone(),
            column_type: summary.result_type(source)?,
        }));
    }

    validate_names(&columns)?;

    Ok(columns)
}

fn folded<'a>(
    source: &Rows<'a>,
    rows: &[u32],
    column: usize,
    fold: Fold,
) -> Result<Value<'a>, Diagnostic> {
    let mut count = 0u32;
    let mut sum = 0.0;
    let mut selected = Value::Null;

    for row in rows {
        let value = source.value(column, row_index(*row)?)?;
        match value {
            Value::Null => continue,
            Value::Error(_) => return Ok(value),
            Value::Number(_)
            | Value::Logical(_)
            | Value::Text(_)
            | Value::Date(_)
            | Value::DateTime(_) => count += 1,
        }

        match fold {
            Fold::Sum | Fold::Average => {
                if let Value::Number(number) = value {
                    sum += number;
                }
            }
            Fold::Min => {
                if selected == Value::Null || compare(value, selected) == Ordering::Less {
                    selected = value;
                }
            }
            Fold::Max => {
                if selected == Value::Null || compare(value, selected) == Ordering::Greater {
                    selected = value;
                }
            }
            Fold::Count => {}
        }
    }

    Ok(match fold {
        Fold::Count => Value::Number(f64::from(count)),
        Fold::Sum if count > 0 => Value::Number(sum),
        Fold::Average if count > 0 => Value::Number(sum / f64::from(count)),
        Fold::Sum | Fold::Average | Fold::Min | Fold::Max => selected,
    })
}
