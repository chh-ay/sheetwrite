//! What a reference reads where its sheet stores no cell.
//!
//! A sheet stores the rows and columns it has, which are fewer than Excel's
//! fixed grid. A cell between the two edges is empty, as in Excel. Only past
//! Excel's edge does no cell exist; no reference can name one.
//!
//! A linked workbook's sheet has only the cells that were saved with the link.
//! What lies past them is unknown, which is `#REF!` and not empty.

use crate::calc::is_external_sheet;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, Value};

/// A written range cut to the size of its sheet.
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

        Ok(Self {
            row_start,
            col_start,
            rows: row_end - row_start + 1,
            columns: col_end - col_start + 1,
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

    /// Its cells on `sheet`; it has at least one.
    pub(super) fn range_on(self, sheet: SheetHandle) -> CellRange {
        CellRange::new(
            sheet,
            u32_from_usize(self.row_start),
            u32_from_usize(self.col_start),
            u32_from_usize(self.row_start + self.rows - 1),
            u32_from_usize(self.col_start + self.columns - 1),
        )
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

/// How many cells `range` holds as the formula writes it.
pub(super) fn written_cells(range: CellRange) -> f64 {
    let rows = range.row_end - range.row_start + 1;
    let columns = range.col_end - range.col_start + 1;
    f64::from(rows) * f64::from(columns)
}

impl CellStore {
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
