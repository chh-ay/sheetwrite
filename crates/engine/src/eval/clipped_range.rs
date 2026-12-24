//! What a reference reads where its sheet stores no cell.
//!
//! A sheet stores the rows and columns it has, which are fewer than Excel's
//! fixed grid. A cell between the two edges is empty, as in Excel. Only past
//! Excel's edge does no cell exist; no reference can name one.
//!
//! A linked workbook's sheet has only the cells that were saved with the link.
//! What lies past them is unknown, which is `#REF!` and not empty.

use crate::calc::is_external_sheet;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, Value};

use super::shape::Extent;

/// The rows and columns that a range may have before the search for the last
/// filled ones is worth it.
const SEARCHED_ROWS: usize = 1024;
const SEARCHED_COLUMNS: usize = 64;

/// A written range cut to what its sheet holds: to its size, and a long range
/// also to the last row and column that aren't empty.
#[derive(Clone, Copy)]
pub(super) struct ClippedRange {
    pub(super) row_start: usize,
    pub(super) col_start: usize,
    pub(super) rows: usize,
    pub(super) columns: usize,
    /// The range starts past the sheet's last row or column, so the sheet
    /// stores none of its cells and all of them are empty.
    pub(super) is_past_edge: bool,
}

impl ClippedRange {
    /// Cuts `range` to its sheet; `#REF!` when the sheet doesn't exist or the
    /// range starts past the saved cells of a linked workbook.
    ///
    /// Past an edge the range keeps its written size, up to that of the
    /// sheet: `A2:A1048576` under a lone header row doesn't become a million
    /// empty cells.
    #[inline]
    pub(super) fn of(store: &CellStore, range: CellRange) -> Result<Self, FormulaError> {
        let data = store
            .sheets
            .get(range.sheet.index())
            .ok_or(FormulaError::Ref)?;

        let row_start = usize_from_u32(range.row_start);
        let col_start = usize_from_u32(range.col_start);
        if !data.cells.contains_cell(row_start, col_start) {
            return Self::past_edge(store, range);
        }

        let row_end = usize_from_u32(range.row_end).min(data.cells.row_count() - 1);
        let col_end = usize_from_u32(range.col_end).min(data.cells.n_cols() - 1);
        let mut rows = row_end - row_start + 1;
        let mut columns = col_end - col_start + 1;
        let is_long = rows > SEARCHED_ROWS || columns > SEARCHED_COLUMNS;
        if is_long && store.unstored_cells_are_empty(range.sheet) {
            let in_rows = row_start..row_end + 1;
            let mut in_columns = col_start..col_end + 1;
            // Never one row or column: a function may read a single cell in
            // another way.
            if columns > SEARCHED_COLUMNS {
                in_columns.end = data
                    .cells
                    .held_columns_end(in_columns.clone(), in_rows.clone())
                    .max(col_start + 2);
                columns = in_columns.len();
            }
            if rows > SEARCHED_ROWS {
                rows = (data.cells.held_end(in_columns, in_rows) - row_start).max(2);
            }
        }

        Ok(Self {
            row_start,
            col_start,
            rows,
            columns,
            is_past_edge: false,
        })
    }

    #[cold]
    #[inline(never)]
    fn past_edge(store: &CellStore, range: CellRange) -> Result<Self, FormulaError> {
        if !store.unstored_cells_are_empty(range.sheet) {
            return Err(FormulaError::Ref);
        }

        let cells = &store.sheets[range.sheet].cells;
        let row_start = usize_from_u32(range.row_start);
        let col_start = usize_from_u32(range.col_start);

        Ok(Self {
            row_start,
            col_start,
            rows: empty_length(row_start, range.row_end, cells.row_count()),
            columns: empty_length(col_start, range.col_end, cells.n_cols()),
            is_past_edge: true,
        })
    }

    pub(super) const fn cell_count(&self) -> usize {
        self.rows.saturating_mul(self.columns)
    }
}

/// How many of the lines `start..=end` a sheet with `count` lines covers, or
/// how many empty ones stand for them when it covers none.
fn empty_length(start: usize, end: u32, count: usize) -> usize {
    let written = usize_from_u32(end) + 1 - start;
    let covered = count.saturating_sub(start);

    written.min(if covered == 0 { count.max(1) } else { covered })
}

impl Extent {
    /// The rows and columns that `range` names, whatever its sheet stores.
    pub(super) const fn written(range: CellRange) -> Self {
        Self {
            rows: usize_from_u32(range.row_end - range.row_start) + 1,
            columns: usize_from_u32(range.col_end - range.col_start) + 1,
        }
    }
}

impl CellStore {
    /// The size of the array that `range` gives: `A1:A20*1` has 20 rows on a
    /// sheet of 8, as in Excel. A linked workbook's array ends with the saved
    /// cells, because nobody knows the ones after them.
    pub(super) fn array_size(&self, range: CellRange) -> Result<Extent, FormulaError> {
        let ClippedRange { rows, columns, .. } = ClippedRange::of(self, range)?;
        Ok(self.written_size(range, Extent { rows, columns }))
    }

    /// [`Self::array_size`] of a `range` whose sheet stores the `stored` part.
    #[inline]
    pub(super) fn written_size(&self, range: CellRange, stored: Extent) -> Extent {
        let written = Extent::written(range);
        if stored == written || self.unstored_cells_are_empty(range.sheet) {
            written
        } else {
            stored
        }
    }

    /// Whether a cell past the last row or column of `sheet` is known to be
    /// empty: not when the sheet is gone or belongs to a linked workbook.
    fn unstored_cells_are_empty(&self, sheet: SheetHandle) -> bool {
        self.is_live(sheet) && !is_external_sheet(&self.tabs.names()[sheet])
    }

    /// The value of a cell that `sheet` doesn't store: empty, or `#REF!` when
    /// nobody knows it.
    #[cold]
    #[inline(never)]
    pub(super) fn unstored_cell(&self, sheet: SheetHandle) -> Value {
        if self.unstored_cells_are_empty(sheet) {
            Value::Blank
        } else {
            Value::Error(FormulaError::Ref)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CellRange, CellStore, ClippedRange, SheetHandle};

    /// `1:100` must cost its filled columns, not all 16,384, in both kinds of
    /// storage; the cut may be late, but never early.
    #[test]
    fn whole_rows_end_with_their_last_filled_column() {
        const COLUMNS: usize = 16_384;
        for rows in [200, 10_000] {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(COLUMNS, rows);
            store.set_number(sheet, 0, 0, 1.0, 0);
            store.set_number(sheet, 99, 4, 5.0, 0);
            let first_rows = CellRange {
                sheet: SheetHandle::from_raw(sheet),
                row_start: 0,
                col_start: 0,
                row_end: 99,
                col_end: 16_383,
            };

            let clipped = ClippedRange::of(&store, first_rows).expect("the sheet exists");

            assert_eq!((clipped.rows, clipped.columns), (100, 5), "{rows} rows");
        }
    }
}
