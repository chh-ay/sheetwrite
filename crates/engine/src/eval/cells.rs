//! The cells that a function gets for an argument, and the array that it gives.
//!
//! `A:A` has 1,048,576 rows on a sheet that stores 8. [`Cells`] holds those 8
//! and one empty row that stands for the others, and so does every array
//! calculated from it. The rows are only given as [`Rows`], which says how many
//! rows each one stands for: a function that forgets the empty rest doesn't
//! compile.

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{CellRange, StringStorage, Value};

use super::shape::Extent;
use column::{Column, ValueSlice};
use stored::StoredCells;

mod build;
mod column;
mod elementwise;
mod few;
mod stored;
#[cfg(test)]
mod tests;

pub(super) use build::CellsBuilder;
pub(super) use column::{ColumnRows, ColumnValues};
pub(super) use elementwise::{
    calculate_elements, calculate_pairs, Elements, OfNumbers, Repeats, Source,
};
pub(super) use few::Few;

/// The most rows of a block, a power of two.
pub(super) const BLOCK_ROWS: usize = 1 << BLOCK_SHIFT;
const BLOCK_SHIFT: u32 = 10;

/// Where cells come from. It decides how some functions read them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    Range(CellRange),
    /// A calculation with single values, although one was written as a range:
    /// `A1:A1+0`.
    OneValue,
    Array,
}

/// [`BLOCK_ROWS`] rows of a calculated array, or fewer in the last block. All
/// columns are cut at the same rows.
#[derive(Clone)]
enum Block {
    Columns(Few<Column>),
    Empty,
}

/// What a row of a [`Tail`] shows.
#[derive(Clone)]
pub(super) enum TailRow {
    Empty,
    Same(Few<Value>),
    /// `ROW(A:A)`: one column that counts up from this number.
    Counting(f64),
}

/// The rows from the end of what comes before it up to `end`.
#[derive(Clone)]
struct Tail {
    end: usize,
    row: TailRow,
}

/// The rows before the tails.
#[derive(Clone)]
enum Body<'a> {
    /// They stay in their sheet, and a block is made when it is read.
    Stored(StoredCells<'a>),
    Calculated(Few<Block>),
}

/// A rectangle of cells, by its written size.
#[derive(Clone)]
pub(super) struct Cells<'a> {
    size: Extent,
    origin: Origin,
    body: Body<'a>,
    body_rows: usize,
    tails: Few<Tail>,
}

/// The columns of rows that lie next to each other. A column past the last one
/// here has the values of the last one.
#[derive(Clone, Copy)]
pub(super) struct Columns<'c>(ColumnsOf<'c>);

#[derive(Clone, Copy)]
enum ColumnsOf<'c> {
    Stored {
        cells: &'c StoredCells<'c>,
        first: usize,
        count: usize,
    },
    Calculated {
        columns: &'c [Column],
        first: usize,
        count: usize,
    },
}

impl<'c> Columns<'c> {
    /// How many columns may differ. The last of them stands for all after it.
    pub(super) fn distinct_count(self) -> usize {
        match self.0 {
            ColumnsOf::Stored { cells, .. } => cells.distinct_columns(),
            ColumnsOf::Calculated { columns, .. } => columns.len(),
        }
    }
    pub(super) fn column(self, index: usize) -> ColumnRows<'c> {
        match self.0 {
            ColumnsOf::Stored {
                cells,
                first,
                count,
            } => cells.column(index, first, count),
            ColumnsOf::Calculated {
                columns,
                first,
                count,
            } => columns
                .get(index)
                .or_else(|| columns.last())
                .map_or(ColumnRows::EMPTY, |column| column.rows(first, count)),
        }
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
    fn distinct_columns(self) -> usize {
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
#[expect(
    variant_size_differences,
    reason = "it lives on the stack while a column is read, and a pointer would cost a read for each value"
)]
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

impl<'a> Cells<'a> {
    /// The cells of `range`, read where `sheet` stores them. Its formulas are
    /// calculated already. `None` for a sheet that is loaded page by page.
    pub(super) fn of_range(
        range: CellRange,
        sheet: &'a crate::cells::CellStorage,
        texts: &'a StringStorage,
    ) -> Option<Self> {
        let size = Extent {
            rows: usize_from_u32(range.row_end - range.row_start) + 1,
            columns: usize_from_u32(range.col_end - range.col_start) + 1,
        };
        let stored = StoredCells::of(range, sheet, texts)?;
        let body_rows = stored.row_count(size.rows);
        let tails = if body_rows < size.rows {
            Few::One(Tail {
                end: size.rows,
                row: TailRow::Empty,
            })
        } else {
            Few::new()
        };

        Some(Self {
            size,
            origin: Origin::Range(range),
            body: Body::Stored(stored),
            body_rows,
            tails,
        })
    }

    /// An array of `size` from its `values`, row by row.
    pub(super) fn from_rows(size: Extent, values: Vec<Value>) -> Cells<'static> {
        debug_assert_eq!(values.len(), size.cells(), "a value for each cell");
        let mut cells = CellsBuilder::new(size, Origin::Array);
        if size.rows == 1 {
            cells.push_tail(TailRow::Same(values.into()), 1);
            return cells.finish();
        }

        let mut values = values.into_iter();
        let mut left = size.rows;
        while left > 0 {
            let count = left.min(BLOCK_ROWS);
            let mut columns: Few<ColumnValues> = (0..size.columns)
                .map(|_| ColumnValues::with_capacity(count))
                .collect();
            for _ in 0..count {
                for column in columns.as_mut_slice() {
                    column.push(values.next().unwrap_or(Value::Blank));
                }
            }
            cells.push_columns(columns, count);
            left -= count;
        }

        cells.finish()
    }

    /// The sum of `measure` over the columns that a calculated array holds.
    fn sum_columns(&self, measure: impl Fn(&Column) -> usize) -> usize {
        let Body::Calculated(blocks) = &self.body else {
            return 0;
        };

        let in_block = |block: &Block| match block {
            Block::Columns(columns) => columns.as_slice().iter().map(&measure).sum(),
            Block::Empty => 0,
        };
        blocks.as_slice().iter().map(in_block).sum()
    }

    /// The memory of the values that are written out, without their texts.
    pub(super) fn held_bytes(&self) -> usize {
        const VALUE_BYTES: usize = size_of::<u8>() + size_of::<u64>();
        let in_tail = |tail: &Tail| match &tail.row {
            TailRow::Same(values) => values.len() * size_of::<Value>(),
            TailRow::Empty | TailRow::Counting(_) => 0,
        };
        self.sum_columns(Column::len) * VALUE_BYTES
            + self.tails.as_slice().iter().map(in_tail).sum::<usize>()
    }

    /// The bytes of the texts that the array holds.
    pub(super) fn text_bytes(&self) -> usize {
        let in_tail = |tail: &Tail| match &tail.row {
            TailRow::Same(values) => values.as_slice().iter().map(text_length).sum(),
            TailRow::Empty | TailRow::Counting(_) => 0,
        };
        self.sum_columns(Column::text_bytes)
            + self.tails.as_slice().iter().map(in_tail).sum::<usize>()
    }

    /// `rows` numbers in one column, counting up from `first`.
    pub(super) fn counting(first: f64, rows: usize) -> Self {
        let mut cells = CellsBuilder::new(Extent { rows, columns: 1 }, Origin::Array);
        cells.push_tail(TailRow::Counting(first), rows);
        cells.finish()
    }

    pub(super) const fn size(&self) -> Extent {
        self.size
    }

    pub(super) const fn origin(&self) -> Origin {
        self.origin
    }

    /// The value at `row` and `column`. The block is found without a search.
    pub(super) fn value(&self, row: usize, column: usize) -> Value {
        self.run_from(row).rows.value(0, column)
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
    fn run_from(&self, row: usize) -> Run<'_> {
        if row >= self.body_rows {
            return self.tail_from(row);
        }

        let left = self.body_rows - row;
        let (count, rows) = match &self.body {
            Body::Stored(cells) => {
                let count = cells.rows_left_in_page(row).min(left);
                let columns = ColumnsOf::Stored {
                    cells,
                    first: row,
                    count,
                };
                (count, Rows::Each(Columns(columns)))
            }
            Body::Calculated(blocks) => {
                let first = row % BLOCK_ROWS;
                let count = (BLOCK_ROWS - first).min(left);
                let rows = match &blocks.as_slice()[row >> BLOCK_SHIFT] {
                    Block::Columns(columns) => Rows::Each(Columns(ColumnsOf::Calculated {
                        columns: columns.as_slice(),
                        first,
                        count,
                    })),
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

    fn tail_from(&self, row: usize) -> Run<'_> {
        debug_assert!(row < self.size.rows, "a row of these cells");
        let tails = self.tails.as_slice();
        let index = tails.partition_point(|tail| tail.end <= row);
        let start = index
            .checked_sub(1)
            .map_or(self.body_rows, |before| tails[before].end);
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

fn text_length(value: &Value) -> usize {
    match value {
        Value::Text(text) => text.len(),
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
    }
}

/// Rows of several arrays, cut where any of them is.
pub(super) struct SharedRun<'c, const COUNT: usize> {
    pub(super) first: usize,
    pub(super) count: usize,
    pub(super) rows: [Rows<'c>; COUNT],
}

/// The rows of `arrays`, which have the same number of them, side by side. A
/// column of `rows` may be longer than `count`.
pub(super) fn shared_runs<'c, const COUNT: usize>(
    arrays: [&'c Cells<'_>; COUNT],
) -> impl Iterator<Item = SharedRun<'c, COUNT>> {
    let row_count = arrays.first().map_or(0, |cells| cells.size.rows);
    debug_assert!(
        arrays.iter().all(|cells| cells.size.rows == row_count),
        "the caller stretches the arrays to one size first"
    );

    let mut next = 0;
    std::iter::from_fn(move || {
        if next >= row_count {
            return None;
        }

        let runs = arrays.map(|cells| cells.run_from(next));
        let count = runs.iter().map(|run| run.count).min()?;
        let shared = SharedRun {
            first: next,
            count,
            rows: runs.map(|run| run.rows),
        };
        next += count;
        Some(shared)
    })
}
