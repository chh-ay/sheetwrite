use std::ops::Range;

use crate::convert::u32_from_usize;
use crate::types::Value;

use super::super::shape::Extent;
use super::{Cells, CellsBuilder, Few, Rows, RowsOfColumn, TailRow, BLOCK_ROWS};

/// A row, and how many rows from there on show the same.
#[derive(Clone, Copy, Debug)]
pub(in crate::eval) struct RowGroup {
    pub(in crate::eval) first: u32,
    pub(in crate::eval) count: u32,
}

impl RowGroup {
    pub(in crate::eval) fn one(row: usize) -> Self {
        Self {
            first: u32_from_usize(row),
            count: 1,
        }
    }
}

impl Cells<'_> {
    /// `rows` as groups: a row that the array holds once for many is one group.
    pub(in crate::eval) fn row_groups(&self, rows: Range<usize>) -> Vec<RowGroup> {
        let mut groups = Vec::new();
        let mut row = rows.start;
        while row < rows.end {
            let run = self.run_from(row);
            let count = run.count.min(rows.end - row);
            match run.rows {
                Rows::Empty | Rows::Same(_) => groups.push(RowGroup {
                    first: u32_from_usize(row),
                    count: u32_from_usize(count),
                }),
                Rows::Each(_) | Rows::Counting(_) => {
                    groups.extend((row..row + count).map(RowGroup::one));
                }
            }
            row += count;
        }
        groups
    }

    /// A copy of `rows` with these `columns`, in their order.
    pub(in crate::eval) fn part(&self, rows: Range<usize>, columns: &[usize]) -> Cells<'static> {
        let size = Extent {
            rows: rows.len(),
            columns: columns.len(),
        };
        if let Some(values) = self.short_values() {
            let picked = rows.flat_map(|row| {
                let start = row * self.size.columns;
                columns
                    .iter()
                    .map(move |column| values[start + column].clone())
            });
            return Cells::from_rows(size, picked.collect());
        }

        let mut copy = CellsBuilder::new(size);
        let mut row = rows.start;
        while row < rows.end {
            let run = self.run_from(row);
            let count = run.count.min(rows.end - row);
            row += count;
            match run.rows {
                Rows::Empty => copy.push_tail(TailRow::Empty, count),
                Rows::Counting(first) if columns.len() == 1 => {
                    copy.push_tail(TailRow::Counting(first), count);
                }
                Rows::Same(_) => {
                    let shown = columns.iter().map(|&column| run.rows.value(0, column));
                    copy.push_tail(TailRow::Same(shown.collect()), count);
                }
                Rows::Each(_) | Rows::Counting(_) => {
                    let picked: Few<RowsOfColumn<'_>> = columns
                        .iter()
                        .map(|&column| run.rows.column(column))
                        .collect();
                    for first in (0..count).step_by(BLOCK_ROWS) {
                        let end = count.min(first + BLOCK_ROWS);
                        let written = picked
                            .as_slice()
                            .iter()
                            .map(|column| (first..end).map(|index| column.value(index)).collect());
                        copy.push_columns(written.collect(), end - first);
                    }
                }
            }
        }
        copy.finish()
    }

    /// An array whose first rows are `values`, row by row, and whose last one
    /// fills it up to `size`.
    pub(in crate::eval) fn with_repeated_end(size: Extent, values: Vec<Value>) -> Cells<'static> {
        let written = values.len() / size.columns;
        if written == size.rows {
            return Cells::from_rows(size, values);
        }

        let last = values[values.len() - size.columns..].to_vec();
        let mut cells = CellsBuilder::new(size);
        cells.push_rows(written, size.columns, values.into_iter());
        cells.push_tail(TailRow::Same(last.into()), size.rows - written);
        cells.finish()
    }
}
