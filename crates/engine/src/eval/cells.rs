//! The cells that a function gets for an argument, and the array that it gives.
//!
//! `A:A` has 1,048,576 rows on a sheet that stores 8. [`Cells`] holds those 8
//! and one empty row that stands for the others, and so does every array
//! calculated from it. The rows are only given as [`Rows`], which says how many
//! rows each one stands for: a function that forgets the empty rest doesn't
//! compile.

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{CellRange, StringStorage, Value};

use super::literal_cell_value;
use super::shape::Extent;

mod build;
mod few;
#[cfg(test)]
mod tests;

pub(super) use build::CellsBuilder;
pub(super) use few::Few;

/// The rows of a block, a power of two. A sheet's pages have the same rows, so
/// a range borrows them.
pub(super) const BLOCK_ROWS: usize = 1 << BLOCK_SHIFT;
const BLOCK_SHIFT: u32 = 10;

/// One column of a block.
#[derive(Clone)]
pub(super) enum Column<'a> {
    /// Borrowed from a sheet. Rows past the end of the slices are empty.
    Stored {
        kinds: &'a [u8],
        payloads: &'a [u64],
        texts: &'a StringStorage,
    },
    Calculated(Vec<Value>),
    /// The same value in every row.
    Same(Value),
}

impl Column<'_> {
    fn value(&self, row: usize) -> Value {
        match self {
            Self::Stored {
                kinds,
                payloads,
                texts,
            } => match (kinds.get(row), payloads.get(row)) {
                (Some(&kind), Some(&payload)) => literal_cell_value(texts, kind, payload),
                _ => Value::Blank,
            },
            Self::Calculated(values) => values.get(row).map_or(Value::Blank, Clone::clone),
            Self::Same(value) => value.clone(),
        }
    }
}

/// Up to [`BLOCK_ROWS`] rows, with all columns cut at the same rows.
#[derive(Clone)]
pub(super) enum Block<'a> {
    Columns(Few<Column<'a>>),
    Empty,
    /// The page has not arrived; the formula that reads it waits.
    NotLoaded,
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

/// A rectangle of cells, by its written size.
#[derive(Clone)]
pub(super) struct Cells<'a> {
    size: Extent,
    /// The range that the cells are, for facts about it that a calculation
    /// keeps. A calculated array has none.
    source: Option<CellRange>,
    /// Where the first row lies in its block.
    offset: usize,
    blocks: Few<Block<'a>>,
    /// How many rows the blocks have.
    block_rows: usize,
    tails: Few<Tail>,
}

/// Rows that lie next to each other. A column past the last one here has the
/// values of the last one.
#[derive(Clone, Copy)]
pub(super) enum Rows<'c, 'a> {
    /// Row `start` of these columns, and the ones after it.
    Each {
        columns: &'c [Column<'a>],
        start: usize,
    },
    Empty,
    Same(&'c [Value]),
    Counting(f64),
    NotLoaded,
}

impl Rows<'_, '_> {
    /// The value at `row`, counted from the first of these rows. `None` when it
    /// isn't loaded.
    pub(super) fn value(self, row: usize, column: usize) -> Option<Value> {
        Some(match self {
            Self::Each { columns, start } => columns
                .get(column)
                .or_else(|| columns.last())
                .map_or(Value::Blank, |found| found.value(start + row)),
            Self::Empty => Value::Blank,
            Self::Same(values) => values
                .get(column)
                .or_else(|| values.last())
                .map_or(Value::Blank, Clone::clone),
            Self::Counting(first) => Value::number(first + f64::from(u32_from_usize(row))),
            Self::NotLoaded => return None,
        })
    }

    fn skip(self, count: usize) -> Self {
        match self {
            Self::Each { columns, start } => Self::Each {
                columns,
                start: start + count,
            },
            Self::Counting(first) => Self::Counting(first + f64::from(u32_from_usize(count))),
            Self::Empty | Self::Same(_) | Self::NotLoaded => self,
        }
    }
}

/// `count` rows, from row `first` on.
#[derive(Clone, Copy)]
pub(super) struct Run<'c, 'a> {
    pub(super) first: usize,
    pub(super) count: usize,
    pub(super) rows: Rows<'c, 'a>,
}

impl<'a> Cells<'a> {
    /// The cells of `range`, borrowed from its sheet: `block_rows` rows in
    /// `blocks`, which start where the sheet's pages do, and empty ones after
    /// them. When the sheet stores fewer columns than the range has, each block
    /// ends with an empty column.
    pub(super) fn of_range(range: CellRange, blocks: Few<Block<'a>>, block_rows: usize) -> Self {
        let size = Extent {
            rows: usize_from_u32(range.row_end - range.row_start) + 1,
            columns: usize_from_u32(range.col_end - range.col_start) + 1,
        };
        let offset = usize_from_u32(range.row_start) % BLOCK_ROWS;
        debug_assert!(
            block_rows == 0 || blocks.len() == (offset + block_rows).div_ceil(BLOCK_ROWS),
            "a block for each page that the stored rows touch"
        );

        let mut tails = Few::new();
        if block_rows < size.rows {
            tails.push(Tail {
                end: size.rows,
                row: TailRow::Empty,
            });
        }
        Self {
            size,
            source: Some(range),
            offset,
            blocks,
            block_rows,
            tails,
        }
    }

    /// `rows` numbers in one column, counting up from `first`.
    pub(super) fn counting(first: f64, rows: usize) -> Self {
        let mut cells = CellsBuilder::new(Extent { rows, columns: 1 });
        cells.push_tail(TailRow::Counting(first), rows);
        cells.finish()
    }

    pub(super) const fn size(&self) -> Extent {
        self.size
    }

    pub(super) const fn source(&self) -> Option<CellRange> {
        self.source
    }

    /// The value at `row` and `column`, or `None` when it isn't loaded. The
    /// block is found without a search.
    pub(super) fn value(&self, row: usize, column: usize) -> Option<Value> {
        let run = self.run_from(row);
        run.rows.value(0, column)
    }

    /// All rows from the first to the last.
    pub(super) fn runs(&self) -> impl Iterator<Item = Run<'_, 'a>> {
        let mut next = 0;
        std::iter::from_fn(move || {
            let run = (next < self.size.rows).then(|| self.run_from(next))?;
            next += run.count;
            Some(run)
        })
    }

    /// `row` and those after it up to the end of its block or tail.
    fn run_from(&self, row: usize) -> Run<'_, 'a> {
        if row >= self.block_rows {
            return self.tail_from(row);
        }

        let place = self.offset + row;
        let start = place % BLOCK_ROWS;
        let rows = match &self.blocks.as_slice()[place >> BLOCK_SHIFT] {
            Block::Columns(columns) => Rows::Each {
                columns: columns.as_slice(),
                start,
            },
            Block::Empty => Rows::Empty,
            Block::NotLoaded => Rows::NotLoaded,
        };
        Run {
            first: row,
            count: (BLOCK_ROWS - start).min(self.block_rows - row),
            rows,
        }
    }

    fn tail_from(&self, row: usize) -> Run<'_, 'a> {
        let mut start = self.block_rows;
        for Tail { end, row: shown } in self.tails.as_slice() {
            if row < *end {
                let rows = match shown {
                    TailRow::Empty => Rows::Empty,
                    TailRow::Same(values) => Rows::Same(values.as_slice()),
                    TailRow::Counting(first) => Rows::Counting(*first),
                };
                return Run {
                    first: row,
                    count: end - row,
                    rows: rows.skip(row - start),
                };
            }
            start = *end;
        }

        // The tails end with the last row, and no caller asks past it.
        Run {
            first: row,
            count: 1,
            rows: Rows::Empty,
        }
    }
}

/// Rows of several arrays, cut where any of them is.
pub(super) struct SharedRun<'c, 'a, const COUNT: usize> {
    pub(super) first: usize,
    pub(super) count: usize,
    pub(super) rows: [Rows<'c, 'a>; COUNT],
}

/// The rows of `arrays`, which have the same number of them, side by side.
pub(super) fn shared_runs<'c, 'a, const COUNT: usize>(
    arrays: [&'c Cells<'a>; COUNT],
) -> impl Iterator<Item = SharedRun<'c, 'a, COUNT>> {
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
