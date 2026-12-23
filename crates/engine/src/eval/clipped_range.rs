//! What a reference reads where its sheet stores no cell.
//!
//! A sheet stores the rows and columns it has, which are fewer than Excel's
//! fixed grid. A cell between the two edges is empty, as in Excel. Only past
//! Excel's edge does no cell exist; no reference can name one.

use crate::convert::usize_from_u32;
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
    /// Cuts `range` to its sheet; `#REF!` when the sheet doesn't exist.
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
        let is_past_edge = !data.cells.contains_cell(row_start, col_start);
        if is_past_edge && !store.is_live(range.sheet) {
            return Err(FormulaError::Ref);
        }

        Ok(Self {
            row_start,
            col_start,
            rows: clipped_length(row_start, range.row_end, data.cells.row_count()),
            columns: clipped_length(col_start, range.col_end, data.cells.n_cols()),
            is_past_edge,
        })
    }

    pub(super) const fn cell_count(&self) -> usize {
        self.rows.saturating_mul(self.columns)
    }
}

/// How many of the lines `start..=end` a sheet with `count` lines covers, or
/// how many empty ones stand for them when it covers none.
#[inline]
fn clipped_length(start: usize, end: u32, count: usize) -> usize {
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
    /// The value of a cell that `sheet` doesn't store: empty, or `#REF!` when
    /// the sheet is gone.
    #[cold]
    #[inline(never)]
    pub(super) fn unstored_cell(&self, sheet: SheetHandle) -> Value {
        if self.is_live(sheet) {
            Value::Blank
        } else {
            Value::Error(FormulaError::Ref)
        }
    }
}
