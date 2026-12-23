use crate::cells::{CellStorage, RawCells};
use crate::convert::usize_from_u32;
use crate::types::{CellRange, StringStorage};

use super::{ColumnRows, ValueSlice, BLOCK_ROWS};

/// The part of a range that its sheet stores. This is the one place that knows
/// how a sheet lays out its cells.
#[derive(Clone, Copy)]
pub(super) struct StoredCells<'a> {
    sheet: &'a CellStorage,
    texts: &'a StringStorage,
    first_row: usize,
    first_column: usize,
    /// The range's columns, stored or not.
    column_count: usize,
}

impl<'a> StoredCells<'a> {
    pub(super) fn of(
        range: CellRange,
        sheet: &'a CellStorage,
        texts: &'a StringStorage,
    ) -> Option<Self> {
        (!sheet.is_paged()).then(|| Self {
            sheet,
            texts,
            first_row: usize_from_u32(range.row_start),
            first_column: usize_from_u32(range.col_start),
            column_count: usize_from_u32(range.col_end - range.col_start) + 1,
        })
    }

    /// The stored columns, and one that stands for the empty ones after them.
    pub(super) fn distinct_columns(&self) -> usize {
        let stored = self.sheet.n_cols().saturating_sub(self.first_column);
        self.column_count.min(stored + 1)
    }

    /// How many of the range's `rows` the sheet stores.
    pub(super) fn row_count(&self, rows: usize) -> usize {
        let stored = self.sheet.row_count().saturating_sub(self.first_row);
        rows.min(stored)
    }

    /// How many columns the sheet stores from the range's first one on.
    pub(super) const fn column_count(&self) -> usize {
        self.sheet.n_cols().saturating_sub(self.first_column)
    }

    pub(super) const fn rows_left_in_page(&self, row: usize) -> usize {
        BLOCK_ROWS - (self.first_row + row) % BLOCK_ROWS
    }

    /// `count` rows of the range's column `index`, from its row `first` on.
    /// Every column that the sheet doesn't store is empty.
    pub(super) fn column(&self, index: usize, first: usize, count: usize) -> ColumnRows<'_> {
        let row = self.first_row + first;
        let column = self.sheet.dense_column(self.first_column + index);
        column.map_or(ColumnRows::EMPTY, |found| {
            let RawCells { kinds, payloads } = found.raw_slices();
            let rows = row..row + count;
            ColumnRows::Each(ValueSlice::stored(
                &kinds[rows.clone()],
                &payloads[rows],
                self.texts,
            ))
        })
    }
}
