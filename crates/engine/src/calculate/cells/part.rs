use std::ops::Range;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::value::types::Value;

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

    let is_same = |column: &RowsOfColumn<'_>| match column {
        RowsOfColumn::Cells(ColumnRows::Same(_)) => true,
        RowsOfColumn::Cells(ColumnRows::Each(_)) => count == 1,
        RowsOfColumn::Counting(_) => false,
    };
    if columns.iter().all(is_same) {
        let row = columns.iter().map(|column| column.value(0)).collect();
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
pub(in crate::calculate) struct RowGroup {
    pub(in crate::calculate) first: u32,
    pub(in crate::calculate) count: u32,
}

/// The groups of `left` and `right`, which cover the same rows, cut where either
/// of them is.
pub(in crate::calculate) fn cut_groups(left: &[RowGroup], right: &[RowGroup]) -> Vec<RowGroup> {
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
pub(in crate::calculate) struct ValueList {
    values: Vec<Value>,
    length: usize,
}

impl ValueList {
    pub(in crate::calculate) const fn len(&self) -> usize {
        self.length
    }

    /// Adds `value` `times` times. Only the last value of the list is held once
    /// for all of them.
    pub(in crate::calculate) fn push(&mut self, value: Value, times: usize) {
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
    pub(in crate::calculate) fn into_column(self) -> Cells {
        let size = Extent {
            rows: self.length,
            columns: 1,
        };
        Cells::with_repeated_end(size, self.values)
    }

    /// The list as a row.
    pub(in crate::calculate) fn into_row(mut self) -> Cells {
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
    pub(in crate::calculate) fn one(row: usize) -> Self {
        Self {
            first: u32_from_usize(row),
            count: 1,
        }
    }
}

impl Cells {
    /// Whether the array holds a row once for many. Most don't, and then
    /// [`Self::row_groups`] is only a list of all rows.
    pub(in crate::calculate) fn repeats_rows(&self) -> bool {
        match &self.body {
            Body::Short(_) => false,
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
    pub(in crate::calculate) fn row_groups(&self, rows: Range<usize>) -> Vec<RowGroup> {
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
    pub(in crate::calculate) fn stacked<'c>(
        arrays: impl IntoIterator<Item = &'c Self>,
        size: Extent,
        pad: &Value,
    ) -> Self {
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
        result.finish()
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
    pub(in crate::calculate) fn side_by_side(arrays: &[&Self], size: Extent, pad: &Value) -> Self {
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
            let mut columns: Vec<RowsOfColumn<'_>> = Vec::with_capacity(size.columns);
            for &(run, width) in &runs {
                columns.extend((0..width).map(|index| run.rows.column(index)));
            }

            push_columns_of(&mut result, &columns, count);
            row += count;
        }
        result.finish()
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
    pub(in crate::calculate) fn part(&self, rows: Range<usize>, columns: &[usize]) -> Self {
        let size = Extent {
            rows: rows.len(),
            columns: columns.len(),
        };
        if size.rows == 1 || size.cells() <= SHORT_CELLS || self.short_values().is_some() {
            let mut picked = Vec::with_capacity(size.cells());
            for row in rows {
                picked.extend(columns.iter().map(|&column| self.value(row, column)));
            }
            return Self::from_rows(size, picked);
        }

        let mut copy = CellsBuilder::new(size);
        self.each_run(rows, |run| {
            let picked: Vec<RowsOfColumn<'_>> = columns
                .iter()
                .map(|&column| run.rows.column(column))
                .collect();
            push_columns_of(&mut copy, &picked, run.count);
        });
        copy.finish()
    }

    /// The `rows` of this array, in that order. The last of them fills the
    /// result up to `size`.
    pub(in crate::calculate) fn picked(&self, rows: &[u32], size: Extent) -> Self {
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
                None => rows.iter().for_each(|&row| values.extend(row_values(row))),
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
    pub(in crate::calculate) fn with_repeated_end(size: Extent, mut values: Vec<Value>) -> Self {
        let written = values.len() / size.columns;
        if written == size.rows {
            return Self::from_rows(size, values);
        }

        let last = values[values.len() - size.columns..].to_vec();
        if size.cells() <= SHORT_CELLS {
            let missing = size.cells() - values.len();
            values.extend(last.into_iter().cycle().take(missing));
            return Self::from_rows(size, values);
        }

        let mut cells = CellsBuilder::new(size);
        cells.push_rows(written, size.columns, &mut values.into_iter());
        cells.push_tail(TailRow::Same(last), size.rows - written);
        cells.finish()
    }
}
