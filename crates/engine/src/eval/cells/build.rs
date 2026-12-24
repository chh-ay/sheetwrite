//! Puts a calculated array together, from the first row to the last.

use crate::types::Value;

use super::super::shape::Extent;
use super::column::{Column, ColumnRows, ColumnValues};
use super::{Block, Blocks, Body, Cells, Rows, Tail, TailRow, BLOCK_ROWS};

pub(in crate::eval) struct CellsBuilder {
    size: Extent,
    blocks: Vec<Block>,
    block_rows: usize,
    /// The block being filled, column by column.
    open: Vec<ColumnValues>,
    open_rows: usize,
    /// Rows after the open block that repeat. They stay tails when nothing
    /// else follows them.
    tails: Vec<Tail>,
}

impl CellsBuilder {
    pub(in crate::eval) const fn new(size: Extent) -> Self {
        Self {
            size,
            blocks: Vec::new(),
            block_rows: 0,
            open: Vec::new(),
            open_rows: 0,
            tails: Vec::new(),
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
    #[inline(never)]
    pub(in crate::eval) fn push_tail(&mut self, row: TailRow, count: usize) {
        if count > 0 {
            let end = self.row_count() + count;
            self.tails.push(Tail { end, row });
        }
    }

    /// Adds `count` rows, up to [`BLOCK_ROWS`], given column by column: at least
    /// one, with a value for each row.
    #[inline(never)]
    pub(in crate::eval) fn push_columns(&mut self, columns: Vec<ColumnValues>, count: usize) {
        debug_assert!(count <= BLOCK_ROWS, "the rows of one block");
        debug_assert!(
            !columns.is_empty()
                && columns
                    .as_slice()
                    .iter()
                    .all(|column| column.len() == count),
            "a value for each row in each column"
        );
        self.write_out_tails();
        if self.open_rows == 0 {
            self.open = columns;
            self.open_rows = count;
        } else {
            let room = count.min(BLOCK_ROWS - self.open_rows);
            self.append(&columns, 0, room);
            if room < count {
                self.close_block();
                self.append(&columns, room, count - room);
            }
        }

        if self.open_rows == BLOCK_ROWS {
            self.close_block();
        }
    }

    /// Adds `count` rows of `values`, given row by row.
    #[inline(never)]
    pub(super) fn push_rows(
        &mut self,
        count: usize,
        column_count: usize,
        values: &mut dyn Iterator<Item = Value>,
    ) {
        let mut add_next = |column: &mut ColumnValues| {
            column.push(values.next().unwrap_or(Value::Blank));
        };
        let mut left = count;
        while left > 0 {
            let in_block = left.min(BLOCK_ROWS);
            let mut columns: Vec<ColumnValues> = (0..column_count)
                .map(|_| ColumnValues::with_capacity(in_block))
                .collect();
            for _ in 0..in_block {
                columns.iter_mut().for_each(&mut add_next);
            }
            self.push_columns(columns, in_block);
            left -= in_block;
        }
    }

    /// Copies `count` rows of `columns`, from row `first` on, to the open block.
    /// Either may have fewer columns, whose last one repeats.
    #[inline(never)]
    fn append(&mut self, added: &[ColumnValues], first: usize, count: usize) {
        while self.open.len() < added.len() {
            let last = self.open.as_slice().last().cloned().unwrap_or_default();
            self.open.push(last);
        }
        for (index, open) in self.open.as_mut_slice().iter_mut().enumerate() {
            let rows = added
                .get(index)
                .or_else(|| added.last())
                .map_or(ColumnRows::EMPTY, |column| {
                    ColumnRows::Each(column.slice(first, count))
                });
            open.extend_from(rows, count);
        }
        self.open_rows += count;
    }

    #[inline(never)]
    fn close_block(&mut self) {
        let columns = std::mem::take(&mut self.open);
        self.open_rows = 0;
        self.push_block(Block::Columns(
            columns.into_iter().map(Column::Each).collect(),
        ));
    }

    fn push_block(&mut self, block: Block) {
        self.blocks.push(block);
        self.block_rows += BLOCK_ROWS;
    }

    /// Only the last rows are tails, so these become blocks when others follow.
    fn write_out_tails(&mut self) {
        let tails = std::mem::take(&mut self.tails);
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
            Some(block) if count == BLOCK_ROWS => self.push_block(block),
            _ => self.push_columns(written_rows(row, start, count), count),
        }
    }

    /// The array, once all its rows were added.
    #[inline(never)]
    pub(in crate::eval) fn finish(mut self) -> Cells<'static> {
        debug_assert_eq!(
            self.row_count(),
            self.size.rows,
            "every row of the array was added"
        );
        let rows = self.block_rows + self.open_rows;
        if self.open_rows > 0 {
            self.close_block();
        }

        Cells {
            size: self.size,
            body: Body::Long(Box::new(Blocks {
                blocks: self.blocks,
                rows,
                tails: self.tails,
            })),
        }
    }
}

/// A block of nothing but `row`, unless its numbers differ.
fn whole_block(row: &TailRow) -> Option<Block> {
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
fn written_rows(row: &TailRow, start: usize, count: usize) -> Vec<ColumnValues> {
    let (rows, column_count) = match row {
        TailRow::Empty => (Rows::Empty, 1),
        TailRow::Same(values) => (Rows::Same(values.as_slice()), values.len()),
        TailRow::Counting(first) => (Rows::Counting(*first), 1),
    };
    let values_of = |column| {
        (start..start + count)
            .map(|index| rows.value(index, column))
            .collect()
    };

    (0..column_count).map(values_of).collect()
}
