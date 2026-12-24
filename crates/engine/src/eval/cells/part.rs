use std::ops::Range;

use crate::convert::{div_floor, u32_from_usize, usize_from_u32};
use crate::types::Value;

use super::super::shape::Extent;
use super::{
    Block, Body, Cells, CellsBuilder, ColumnRows, ColumnValues, Rows, RowsOfColumn, Run, TailRow,
    BLOCK_ROWS, BLOCK_SHIFT, SHORT_CELLS,
};

/// Adds `count` rows of `columns`, once when they all show the same.
fn push_columns_of(result: &mut CellsBuilder, columns: &[RowsOfColumn<'_>], count: usize) {
    if let &[RowsOfColumn::Counting(first)] = columns {
        result.push_tail(TailRow::Counting(first), count);
        return;
    }

    let one_row: Option<Vec<Value>> = columns
        .iter()
        .map(|column| match column {
            RowsOfColumn::Cells(ColumnRows::Same(value)) => Some((*value).clone()),
            RowsOfColumn::Cells(ColumnRows::Each(_)) if count == 1 => Some(column.value(0)),
            RowsOfColumn::Cells(ColumnRows::Each(_)) | RowsOfColumn::Counting(_) => None,
        })
        .collect();
    if let Some(row) = one_row {
        result.push_tail(TailRow::Same(row), count);
        return;
    }

    for first in (0..count).step_by(BLOCK_ROWS) {
        let end = count.min(first + BLOCK_ROWS);
        let written = columns
            .iter()
            .map(|column| (first..end).map(|index| column.value(index)).collect());
        result.push_columns(written.collect(), end - first);
    }
}

/// A row, and how many rows from there on show the same.
#[derive(Clone, Copy, Debug)]
pub(in crate::eval) struct RowGroup {
    pub(in crate::eval) first: u32,
    pub(in crate::eval) count: u32,
}

/// The groups of `left` and `right`, which cover the same rows, cut where either
/// of them is.
pub(in crate::eval) fn cut_groups(left: &[RowGroup], right: &[RowGroup]) -> Vec<RowGroup> {
    let mut cut = Vec::with_capacity(left.len().max(right.len()));
    let mut ends = left
        .iter()
        .map(|group| group.first + group.count)
        .peekable();
    let mut other_ends = right
        .iter()
        .map(|group| group.first + group.count)
        .peekable();
    let mut first = 0;
    while let (Some(&end), Some(&other_end)) = (ends.peek(), other_ends.peek()) {
        let next = end.min(other_end);
        cut.push(RowGroup {
            first,
            count: next - first,
        });
        ends.next_if_eq(&next);
        other_ends.next_if_eq(&next);
        first = next;
    }
    cut
}

/// Values one after the other, the last one often many times.
#[derive(Default)]
pub(in crate::eval) struct ValueList {
    values: Vec<Value>,
    length: usize,
}

impl ValueList {
    pub(in crate::eval) const fn len(&self) -> usize {
        self.length
    }

    /// Adds `value` `times` times. Only the last value of the list is held once
    /// for all of them.
    pub(in crate::eval) fn push(&mut self, value: Value, times: usize) {
        if let Some(last) = self
            .values
            .last()
            .filter(|_| self.values.len() < self.length)
        {
            let repeated = last.clone();
            self.values.resize(self.length, repeated);
        }
        self.values.push(value);
        self.length += times;
    }

    /// The list as a column.
    pub(in crate::eval) fn into_column(self) -> Cells<'static> {
        let size = Extent {
            rows: self.length,
            columns: 1,
        };
        Cells::with_repeated_end(size, self.values)
    }

    /// The list as a row.
    pub(in crate::eval) fn into_row(mut self) -> Cells<'static> {
        if let Some(last) = self.values.last().cloned() {
            self.values.resize(self.length, last);
        }
        let size = Extent {
            rows: 1,
            columns: self.length,
        };
        Cells::from_rows(size, self.values)
    }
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
    /// Whether the array holds a row once for many. Most don't, and then
    /// [`Self::row_groups`] is only a list of all rows.
    pub(in crate::eval) fn repeats_rows(&self) -> bool {
        match &self.body {
            Body::Short(_) => false,
            Body::Stored { rows, .. } => *rows < self.size.rows,
            Body::Long(long) => {
                !long.tails.is_empty()
                    || long
                        .blocks
                        .iter()
                        .any(|block| matches!(block, Block::Empty))
            }
        }
    }

    /// `rows` as groups: a row that the array holds once for many is one group.
    pub(in crate::eval) fn row_groups(&self, rows: Range<usize>) -> Vec<RowGroup> {
        if self.short_values().is_some() {
            return rows.map(RowGroup::one).collect();
        }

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

    /// `arrays` one below the other, in a result of `size`; `pad` fills the
    /// columns that some of them lack, and the rows after the last one.
    pub(in crate::eval) fn stacked<'c>(
        arrays: impl IntoIterator<Item = &'c Cells<'c>>,
        size: Extent,
        pad: &Value,
    ) -> Cells<'static> {
        let mut result = CellsBuilder::new(size);
        let mut rows = 0;
        for cells in arrays {
            cells.each_run(0..cells.size.rows, |run| {
                let own = (0..cells.size.columns).map(|index| run.rows.column(index));
                let padding = RowsOfColumn::Cells(ColumnRows::Same(pad));
                let columns: Vec<RowsOfColumn<'_>> = own
                    .chain(std::iter::repeat(padding))
                    .take(size.columns)
                    .collect();
                push_columns_of(&mut result, &columns, run.count);
            });
            rows += cells.size.rows;
        }
        result.push_tail(TailRow::Same(vec![pad.clone()]), size.rows - rows);
        result.finish().shortened()
    }

    /// [`Self::run_from`], and rows of `pad` up to row `end` past the last one.
    fn run_or<'c>(&'c self, pad: &'c Value, row: usize, end: usize) -> Run<'c> {
        if row < self.size.rows {
            return self.run_from(row);
        }

        Run {
            first: row,
            count: end - row,
            rows: Rows::Same(std::slice::from_ref(pad)),
        }
    }

    /// `arrays` side by side, in a result of `size`; `pad` fills the rows that
    /// some of them lack.
    pub(in crate::eval) fn side_by_side(
        arrays: &[&Self],
        size: Extent,
        pad: &Value,
    ) -> Cells<'static> {
        let mut result = CellsBuilder::new(size);
        let mut row = 0;
        while row < size.rows {
            let runs: Vec<(Run<'_>, usize)> = arrays
                .iter()
                .map(|cells| (cells.run_or(pad, row, size.rows), cells.size.columns))
                .collect();

            let count = runs
                .iter()
                .map(|(run, _)| run.count)
                .min()
                .unwrap_or(size.rows - row);
            let columns: Vec<RowsOfColumn<'_>> = runs
                .iter()
                .flat_map(|&(run, width)| (0..width).map(move |index| run.rows.column(index)))
                .collect();

            push_columns_of(&mut result, &columns, count);
            row += count;
        }
        result.finish().shortened()
    }

    fn each_run<'c>(&'c self, rows: Range<usize>, mut read: impl FnMut(Run<'c>)) {
        let mut row = rows.start;
        while row < rows.end {
            let mut run = self.run_from(row);
            run.count = run.count.min(rows.end - row);
            row += run.count;
            read(run);
        }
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
        self.each_run(rows, |run| {
            let picked: Vec<RowsOfColumn<'_>> = columns
                .iter()
                .map(|&column| run.rows.column(column))
                .collect();
            push_columns_of(&mut copy, &picked, run.count);
        });
        copy.finish().shortened()
    }

    /// The `rows` of this array, in that order. The last of them fills the
    /// result up to `size`.
    pub(in crate::eval) fn picked(&self, rows: &[u32], size: Extent) -> Cells<'static> {
        let row_values = |row: u32| {
            let from = usize_from_u32(row);
            (0..size.columns).map(move |column| self.value(from, column))
        };
        if size.rows == 1 || size.cells() <= SHORT_CELLS {
            let mut values = Vec::with_capacity(rows.len() * size.columns);
            match self.short_values() {
                Some(held) => rows.iter().for_each(|&row| {
                    let start = usize_from_u32(row) * size.columns;
                    values.extend_from_slice(&held[start..start + size.columns]);
                }),
                None => values.extend(rows.iter().flat_map(|&row| row_values(row))),
            }
            return Self::with_repeated_end(size, values);
        }

        let mut result = CellsBuilder::new(size);
        for in_block in rows.chunks(BLOCK_ROWS) {
            let columns = (0..size.columns)
                .map(|column| self.picked_column(column, in_block))
                .collect();
            result.push_columns(columns, in_block.len());
        }
        if let (Some(&last), true) = (rows.last(), rows.len() < size.rows) {
            let filling = TailRow::Same(row_values(last).collect());
            result.push_tail(filling, size.rows - rows.len());
        }
        result.finish()
    }

    fn picked_column(&self, column: usize, rows: &[u32]) -> ColumnValues {
        let held = |row: usize| {
            let Body::Long(long) = &self.body else {
                return None;
            };
            let block = (row < long.rows).then(|| &long.blocks[row >> BLOCK_SHIFT])?;
            let Block::Columns(columns) = block else {
                return None;
            };
            columns.get(column).or_else(|| columns.last())
        };

        let mut values = ColumnValues::with_capacity(rows.len());
        for row in rows.iter().map(|&row| usize_from_u32(row)) {
            match held(row) {
                Some(found) => values.push_from(found, row % BLOCK_ROWS),
                None => values.push(self.value(row, column)),
            }
        }
        values
    }

    /// An array whose first rows are `values`, row by row, and whose last one
    /// fills it up to `size`.
    pub(in crate::eval) fn with_repeated_end(size: Extent, values: Vec<Value>) -> Cells<'static> {
        let written = div_floor(values.len(), size.columns);
        if written == size.rows {
            return Cells::from_rows(size, values);
        }

        let last = values[values.len() - size.columns..].to_vec();
        let mut cells = CellsBuilder::new(size);
        cells.push_rows(written, size.columns, &mut values.into_iter());
        cells.push_tail(TailRow::Same(last), size.rows - written);
        cells.finish()
    }
}
