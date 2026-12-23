//! Puts a calculated array together, from the first row to the last.

use crate::types::Value;

use super::super::shape::Extent;
use super::{Block, Cells, Column, Few, Rows, Tail, TailRow, BLOCK_ROWS};

pub(in crate::eval) struct CellsBuilder {
    size: Extent,
    blocks: Few<Block<'static>>,
    block_rows: usize,
    /// The block being filled, column by column.
    open: Few<Vec<Value>>,
    open_rows: usize,
    /// Rows after the open block that repeat. They stay tails when nothing
    /// else follows them.
    tails: Few<Tail>,
}

impl CellsBuilder {
    pub(in crate::eval) const fn new(size: Extent) -> Self {
        Self {
            size,
            blocks: Few::new(),
            block_rows: 0,
            open: Few::new(),
            open_rows: 0,
            tails: Few::new(),
        }
    }

    fn row_count(&self) -> usize {
        let before_tails = self.block_rows + self.open_rows;
        self.tails
            .as_slice()
            .last()
            .map_or(before_tails, |tail| tail.end)
    }

    /// Adds `count` rows of one kind, without writing them out.
    pub(in crate::eval) fn push_tail(&mut self, row: TailRow, count: usize) {
        if count > 0 {
            let end = self.row_count() + count;
            self.tails.push(Tail { end, row });
        }
    }

    /// Adds `count` rows, up to [`BLOCK_ROWS`], given column by column.
    pub(in crate::eval) fn push_columns(&mut self, columns: Few<Vec<Value>>, count: usize) {
        self.write_out_tails();
        if self.open_rows == 0 && count == BLOCK_ROWS {
            self.push_block(columns);
            return;
        }

        let room = BLOCK_ROWS - self.open_rows;
        let mut parts = columns;
        let mut left = count;
        if left >= room && self.open_rows > 0 {
            let rest = parts.split_columns(room);
            self.append(parts);
            self.close_block();
            parts = rest;
            left -= room;
        }
        if left > 0 {
            self.append(parts);
            self.open_rows += left;
        }
    }

    /// Joins `columns` to the open block. Either may have fewer columns, whose
    /// last one repeats.
    fn append(&mut self, columns: Few<Vec<Value>>) {
        if self.open_rows == 0 {
            self.open = columns;
            return;
        }

        self.open.widen(columns.len());
        let mut added = columns;
        added.widen(self.open.len());
        for (open, more) in self.open.iter_mut().zip(added.iter_mut()) {
            open.append(more);
        }
    }

    fn close_block(&mut self) {
        let columns = std::mem::replace(&mut self.open, Few::new());
        self.open_rows = 0;
        self.push_block(columns);
    }

    fn push_block(&mut self, columns: Few<Vec<Value>>) {
        self.blocks
            .push(Block::Columns(columns.map(Column::Calculated)));
        self.block_rows += BLOCK_ROWS;
    }

    /// Only the last rows are tails, so these become blocks when others follow.
    fn write_out_tails(&mut self) {
        let tails = std::mem::replace(&mut self.tails, Few::new());
        for Tail { end, row } in tails.as_slice() {
            let first = self.row_count();
            while self.row_count() < *end {
                let written = self.row_count() - first;
                let count = (end - self.row_count()).min(BLOCK_ROWS - self.open_rows);
                self.write_out(row, written, count);
            }
        }
    }

    /// Adds `count` rows of a tail to one block, from the tail's row `start` on.
    fn write_out(&mut self, row: &TailRow, start: usize, count: usize) {
        match whole_block(row) {
            Some(block) if count == BLOCK_ROWS => {
                self.blocks.push(block);
                self.block_rows += BLOCK_ROWS;
            }
            _ => self.push_columns(written_rows(row, start, count), count),
        }
    }

    /// The array, once all its rows were added.
    pub(in crate::eval) fn finish(mut self) -> Cells<'static> {
        debug_assert_eq!(
            self.row_count(),
            self.size.rows,
            "every row of the array was added"
        );
        let block_rows = self.block_rows + self.open_rows;
        if self.open_rows > 0 {
            self.close_block();
        }

        Cells {
            size: self.size,
            source: None,
            offset: 0,
            blocks: self.blocks,
            block_rows,
            tails: self.tails,
        }
    }
}

/// A block of nothing but `row`, unless its numbers differ.
fn whole_block(row: &TailRow) -> Option<Block<'static>> {
    match row {
        TailRow::Empty => Some(Block::Empty),
        TailRow::Same(values) => Some(Block::Columns(
            values
                .as_slice()
                .iter()
                .cloned()
                .map(Column::Same)
                .collect(),
        )),
        TailRow::Counting(_) => None,
    }
}

/// `count` rows of a tail, from its row `start` on.
fn written_rows(row: &TailRow, start: usize, count: usize) -> Few<Vec<Value>> {
    let (rows, column_count) = match row {
        TailRow::Empty => (Rows::Empty, 1),
        TailRow::Same(values) => (Rows::Same(values.as_slice()), values.len()),
        TailRow::Counting(first) => (Rows::Counting(*first), 1),
    };
    let values_of = |column| {
        (start..start + count)
            .map(|index| rows.value(index, column).unwrap_or(Value::Blank))
            .collect()
    };

    (0..column_count).map(values_of).collect()
}

impl Few<Vec<Value>> {
    /// Cuts every column at `row` and gives what comes after it.
    fn split_columns(&mut self, row: usize) -> Self {
        self.iter_mut()
            .map(|column| column.split_off(row))
            .collect()
    }

    /// Repeats the last column until there are `count`.
    fn widen(&mut self, count: usize) {
        while self.len() < count {
            let last = self.as_slice().last().cloned().unwrap_or_default();
            self.push(last);
        }
    }
}
