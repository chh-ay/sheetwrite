//! The cells that a function gets for an argument, and the array that it gives.
//!
//! `A:A` has 1,048,576 rows on a sheet that stores 8. [`Cells`] holds those 8
//! and one empty row that stands for the others, and so does every array
//! calculated from it. The rows are only given as [`Rows`], which says how many
//! rows each one stands for: a function that forgets the empty rest doesn't
//! compile.

use crate::convert::u32_from_usize;
use crate::types::Value;

use super::shape::Extent;
use column::Column;
use short::ShortValues;

mod build;
mod column;
mod elementwise;
mod few;
mod part;
mod short;
#[cfg(test)]
mod tests;
mod values;

pub(super) use build::CellsBuilder;
pub(super) use column::ColumnRows;
pub(super) use column::ColumnValues;
pub(super) use column::ValueSlice;
pub(super) use elementwise::calculate_elements;
pub(super) use elementwise::calculate_pairs;
pub(super) use elementwise::Elements;
pub(super) use elementwise::NumberRule;
pub(super) use elementwise::OfNumbers;
pub(super) use elementwise::OtherOperand;
pub(super) use elementwise::PairRule;
pub(super) use elementwise::Repeats;
pub(super) use elementwise::ShortOperand;
pub(super) use elementwise::Source;
pub(super) use few::Few;
pub(super) use part::cut_groups;
pub(super) use part::RowGroup;
pub(super) use part::ValueList;
pub(super) use values::CellsInOrder;
pub(super) use values::EachValue;

/// The most rows of a block, a power of two.
pub(super) const BLOCK_ROWS: usize = 1 << BLOCK_SHIFT;
const BLOCK_SHIFT: u32 = 10;

/// [`BLOCK_ROWS`] rows of a calculated array, or fewer in the last block. All
/// columns are cut at the same rows.
#[derive(Clone)]
enum Block {
    Columns(Vec<Column>),
    Empty,
}

impl Block {
    #[inline]
    fn value(&self, row: usize, column: usize) -> Value {
        match self {
            Self::Columns(columns) => {
                let held = columns.as_slice();
                held.get(column)
                    .or_else(|| held.last())
                    .map_or(Value::Blank, |found| found.value(row))
            }
            Self::Empty => Value::Blank,
        }
    }
}

/// What a row of a [`Tail`] shows.
#[derive(Clone)]
pub(super) enum TailRow {
    Empty,
    Same(Vec<Value>),
    /// `ROW(A:A)`: one column that counts up from this number.
    Counting(f64),
}

/// The rows from the end of what comes before it up to `end`.
#[derive(Clone)]
struct Tail {
    end: usize,
    row: TailRow,
}

/// The most cells of an array that is kept without blocks. Most calculated
/// arrays are this short, and setting up blocks takes longer than their values.
pub(super) const SHORT_CELLS: usize = 64;

#[derive(Clone)]
enum Body {
    /// Up to [`SHORT_CELLS`] values, row by row.
    Short(ShortValues),
    /// Behind a pointer: calls nested inside one another each keep an array on
    /// the stack.
    Long(Box<Blocks>),
}

/// The first `rows` of an array, and its tails.
#[derive(Clone)]
struct Blocks {
    blocks: Vec<Block>,
    rows: usize,
    tails: Vec<Tail>,
}

/// A rectangle of cells, by its written size.
#[derive(Clone)]
pub(super) struct Cells {
    size: Extent,
    body: Body,
}

/// The columns of rows that lie next to each other. A column past the last one
/// here has the values of the last one.
#[derive(Clone, Copy)]
pub(super) struct Columns<'c> {
    columns: &'c [Column],
    first: usize,
    count: usize,
}

impl<'c> Columns<'c> {
    /// How many columns may differ. The last of them stands for all after it.
    pub(super) const fn distinct_count(self) -> usize {
        self.columns.len()
    }

    pub(super) fn column(self, index: usize) -> ColumnRows<'c> {
        self.columns
            .get(index)
            .or_else(|| self.columns.last())
            .map_or(ColumnRows::EMPTY, |column| {
                column.rows(self.first, self.count)
            })
    }
}

/// Rows that lie next to each other.
#[derive(Clone, Copy)]
pub(super) enum Rows<'c> {
    Each(Columns<'c>),
    Empty,
    /// The same values in every row; a column past the last has its value.
    Same(&'c [Value]),
    Counting(f64),
}

impl Rows<'_> {
    /// How many columns there are before the last one repeats.
    pub(super) const fn distinct_columns(self) -> usize {
        match self {
            Self::Each(columns) => columns.distinct_count(),
            Self::Same(values) => values.len(),
            Self::Empty | Self::Counting(_) => 1,
        }
    }

    /// The value at `row`, counted from the first of these rows. To read many,
    /// find the [`Self::column`] once.
    pub(super) fn value(self, row: usize, column: usize) -> Value {
        self.column(column).value(row)
    }
}

impl<'c> Rows<'c> {
    pub(super) fn column(self, index: usize) -> RowsOfColumn<'c> {
        RowsOfColumn::Cells(match self {
            Self::Each(columns) => columns.column(index),
            Self::Empty => ColumnRows::EMPTY,
            Self::Same(values) => values
                .get(index)
                .or_else(|| values.last())
                .map_or(ColumnRows::EMPTY, ColumnRows::Same),
            Self::Counting(first) => return RowsOfColumn::Counting(first),
        })
    }
}

/// One column of [`Rows`].
#[derive(Clone, Copy)]
pub(super) enum RowsOfColumn<'c> {
    Cells(ColumnRows<'c>),
    Counting(f64),
}

impl RowsOfColumn<'_> {
    #[inline]
    pub(super) fn value(self, row: usize) -> Value {
        match self {
            Self::Cells(cells) => cells.value(row),
            Self::Counting(first) => Value::number(first + f64::from(u32_from_usize(row))),
        }
    }
}

/// `count` rows, from row `first` on.
#[derive(Clone, Copy)]
pub(super) struct Run<'c> {
    pub(super) first: usize,
    pub(super) count: usize,
    pub(super) rows: Rows<'c>,
}

impl Cells {
    /// An array of `size` from its `values`, row by row.
    pub(super) fn from_rows(size: Extent, values: Vec<Value>) -> Self {
        debug_assert_eq!(values.len(), size.cells(), "a value for each cell");
        if values.len() <= SHORT_CELLS {
            return Self::short(size, values.into());
        }

        if size.rows == 1 {
            let mut cells = CellsBuilder::new(size);
            cells.push_tail(TailRow::Same(values), 1);
            return cells.finish();
        }
        Self::blocks_of(size, &mut values.into_iter())
    }

    /// An array of `size` in blocks, however short it is.
    fn blocks_of(size: Extent, values: &mut dyn Iterator<Item = Value>) -> Self {
        let mut cells = CellsBuilder::new(size);
        cells.push_rows(size.rows, size.columns, values);
        cells.finish_in_blocks()
    }

    /// An array of empty cells.
    #[cold]
    #[inline(never)]
    pub(super) fn empty(size: Extent) -> Self {
        if size.cells() <= SHORT_CELLS {
            return Self::short(size, vec![Value::Blank; size.cells()].into());
        }

        let mut cells = CellsBuilder::new(size);
        cells.push_tail(TailRow::Empty, size.rows);
        cells.finish()
    }

    /// An array of one cell.
    pub(super) const fn one(value: Value) -> Self {
        Self::short(Extent::CELL, ShortValues::One(value))
    }

    /// An array of up to [`SHORT_CELLS`] `values`, row by row.
    const fn short(size: Extent, values: ShortValues) -> Self {
        Self {
            size,
            body: Body::Short(values),
        }
    }

    /// The sum over the values that a calculated array holds: `of_column` for
    /// those in blocks, and `of_value` for each other one.
    fn sum_held(
        &self,
        of_column: impl Fn(&Column) -> usize,
        of_value: impl Fn(&Value) -> usize,
    ) -> usize {
        let of_values = |values: &[Value]| values.iter().map(&of_value).sum::<usize>();
        let long = match &self.body {
            Body::Short(values) => return of_values(values.as_slice()),
            Body::Long(blocks) => blocks,
        };

        let in_block = |block: &Block| match block {
            Block::Columns(columns) => columns.iter().map(&of_column).sum(),
            Block::Empty => 0,
        };
        let in_tail = |tail: &Tail| match &tail.row {
            TailRow::Same(values) => of_values(values),
            TailRow::Empty | TailRow::Counting(_) => 0,
        };
        long.blocks.iter().map(in_block).sum::<usize>()
            + long.tails.iter().map(in_tail).sum::<usize>()
    }

    /// This array without blocks, when it is short.
    fn shortened(self) -> Self {
        if self.size.cells() > SHORT_CELLS || matches!(self.body, Body::Short(_)) {
            return self;
        }

        let values = self.written_out();
        Self::short(self.size, values.into())
    }

    /// How many values are written out.
    #[inline]
    pub(super) fn held_cells(&self) -> usize {
        if let Body::Short(values) = &self.body {
            return values.as_slice().len();
        }

        self.sum_held(Column::len, |_| 1)
    }

    /// The memory of the values that are written out, without their texts.
    pub(super) fn held_bytes(&self) -> usize {
        const VALUE_BYTES: usize = size_of::<u8>() + size_of::<u64>();
        self.sum_held(|column| column.len() * VALUE_BYTES, |_| size_of::<Value>())
    }

    /// The bytes of the texts that the array holds.
    pub(super) fn text_bytes(&self) -> usize {
        self.sum_held(Column::text_bytes, text_length)
    }

    /// `rows` numbers in one column, counting up from `first`.
    pub(super) fn counting(first: f64, rows: usize) -> Self {
        let size = Extent { rows, columns: 1 };
        if rows <= SHORT_CELLS {
            let numbers = Rows::Counting(first);
            let values = (0..rows).map(|row| numbers.value(row, 0));
            return Self::from_rows(size, values.collect());
        }

        let mut cells = CellsBuilder::new(size);
        cells.push_tail(TailRow::Counting(first), rows);
        cells.finish()
    }

    pub(super) const fn size(&self) -> Extent {
        self.size
    }

    /// The value at `row` and `column`. The block is found without a search.
    pub(super) fn value(&self, row: usize, column: usize) -> Value {
        match &self.body {
            Body::Short(values) => values.as_slice()[row * self.size.columns + column].clone(),
            Body::Long(long) if row < long.rows => {
                long.blocks.as_slice()[row >> BLOCK_SHIFT].value(row % BLOCK_ROWS, column)
            }
            Body::Long(_) => self.run_from(row).rows.value(0, column),
        }
    }

    /// All rows from the first to the last.
    pub(super) fn runs(&self) -> impl Iterator<Item = Run<'_>> {
        let mut next = 0;
        std::iter::from_fn(move || {
            let run = (next < self.size.rows).then(|| self.run_from(next))?;
            next += run.count;
            Some(run)
        })
    }

    /// `row` and those after it up to the end of its block or tail.
    pub(super) fn run_from(&self, row: usize) -> Run<'_> {
        let (count, rows) = match &self.body {
            Body::Short(values) => {
                let start = row * self.size.columns;
                let in_row = &values.as_slice()[start..start + self.size.columns];
                (1, Rows::Same(in_row))
            }
            Body::Long(blocks) if row >= blocks.rows => return blocks.tail_from(row),
            Body::Long(long) => {
                let first = row % BLOCK_ROWS;
                let count = (BLOCK_ROWS - first).min(long.rows - row);
                let rows = match &long.blocks.as_slice()[row >> BLOCK_SHIFT] {
                    Block::Columns(columns) => Rows::Each(Columns {
                        columns: columns.as_slice(),
                        first,
                        count,
                    }),
                    Block::Empty => Rows::Empty,
                };
                (count, rows)
            }
        };

        Run {
            first: row,
            count,
            rows,
        }
    }

    /// The values of a short array, to be overwritten.
    pub(super) const fn short_values_mut(&mut self) -> Option<&mut [Value]> {
        match &mut self.body {
            Body::Short(values) => Some(values.as_mut_slice()),
            Body::Long(_) => None,
        }
    }

    /// The values of a short array, row by row.
    pub(super) const fn short_values(&self) -> Option<&[Value]> {
        match &self.body {
            Body::Short(values) => Some(values.as_slice()),
            Body::Long(_) => None,
        }
    }
}

impl Blocks {
    fn tail_from(&self, row: usize) -> Run<'_> {
        let tails = self.tails.as_slice();
        let index = tails.partition_point(|tail| tail.end <= row);
        let start = index
            .checked_sub(1)
            .map_or(self.rows, |before| tails[before].end);
        let Tail { end, row: shown } = &tails[index];

        Run {
            first: row,
            count: end - row,
            rows: match shown {
                TailRow::Empty => Rows::Empty,
                TailRow::Same(values) => Rows::Same(values.as_slice()),
                TailRow::Counting(first) => {
                    Rows::Counting(first + f64::from(u32_from_usize(row - start)))
                }
            },
        }
    }
}

pub(super) fn text_length(value: &Value) -> usize {
    match value {
        Value::Text(text) => text.len(),
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
    }
}
