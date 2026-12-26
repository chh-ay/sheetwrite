use std::cmp::Ordering;

use sheetwrite_document::query::QueryColumnIds;

use crate::buffers::{at, flat_index, row_index};
use crate::column::{compare, Batch, Value};
use crate::limits::Diagnostic;

/// Composite keys compare left to right; null equals null and sorts before every other value.
#[expect(
    clippy::too_many_arguments,
    reason = "the comparator of every key sort and merge; passing each side as a struct made \
          join and group 3-4% slower in packages/queries/bench.ts on the Mac (Apple \
          Silicon, Bun)"
)]
pub(crate) fn compare_keys(
    left: &Batch,
    right: &Batch,
    left_keys: &[u32],
    right_keys: &[u32],
    left_row: u32,
    right_row: u32,
) -> Result<Ordering, Diagnostic> {
    for (left_column, right_column) in left_keys.iter().zip(right_keys) {
        let order = compare(
            left.value(row_index(*left_column)?, row_index(left_row)?)?,
            right.value(row_index(*right_column)?, row_index(right_row)?)?,
        );
        if order != Ordering::Equal {
            return Ok(order);
        }
    }

    Ok(Ordering::Equal)
}

/// Error keys fail before sorting; row-id ties avoid a stable-sort scratch buffer.
pub(crate) fn sorted_rows(batch: &Batch, keys: &[u32]) -> Result<Vec<u32>, Diagnostic> {
    for column in keys {
        for row in 0..batch.row_count() {
            if matches!(batch.value(row_index(*column)?, row)?, Value::Error(_)) {
                return Err(Diagnostic {
                    column: Some(
                        at(&batch.columns, row_index(*column)?)?
                            .id()
                            .as_str()
                            .to_owned(),
                    ),
                    row: Some(row),
                    ..Diagnostic::new("key-error")
                });
            }
        }
    }

    let count = flat_index(batch.row_count())?;
    let mut rows: Vec<u32> = (0..count).collect();
    let mut failure = None;

    rows.sort_unstable_by(|left, right| {
        match compare_keys(batch, batch, keys, keys, *left, *right) {
            Ok(order) => order.then_with(|| left.cmp(right)),
            Err(issue) => {
                failure = Some(issue);
                Ordering::Equal
            }
        }
    });

    if let Some(issue) = failure {
        return Err(issue);
    }

    Ok(rows)
}

/// The column index of each id, in order. An id listed twice is a `duplicate-column` error, so
/// the output cannot hold two columns with one identity.
pub(crate) fn indexes(batch: &Batch, ids: &QueryColumnIds) -> Result<Vec<u32>, Diagnostic> {
    let columns = ids
        .as_slice()
        .iter()
        .map(|id| batch.column_index(id).and_then(flat_index))
        .collect::<Result<Vec<_>, _>>()?;
    if columns
        .iter()
        .enumerate()
        .any(|(index, column)| columns.iter().take(index).any(|prior| prior == column))
    {
        return Err(Diagnostic::new("duplicate-column"));
    }

    Ok(columns)
}
