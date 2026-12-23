//! The spill queries and settings the host reads and writes: the merge and
//! protection ranges a spill may not cover, each cell's spill owner, the
//! installed spills, and the mask of derived spill cells for a window.

use sheetwrite_base::Axis;

use super::*;
use crate::calc::{SHEET_COLS, SHEET_ROWS};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::spill::SpillRange;

impl CellStore {
    pub fn set_spill_blockers(&mut self, sheet: u32, bounds: &[u32]) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if !bounds.len().is_multiple_of(4) || bounds.len().div_euclid(4) > 100_000 {
            return false;
        }
        let Some(data) = self.sheets.get(handle.index()) else {
            return false;
        };
        let mut blockers = Vec::with_capacity(bounds.len().div_euclid(4));
        for range in bounds.as_chunks::<4>().0 {
            if range[0] > range[2]
                || range[1] > range[3]
                || !data
                    .cells
                    .contains_cell(range[2] as usize, range[3] as usize)
            {
                return false;
            }
            blockers.push(SpillBlocker {
                row_start: range[0],
                col_start: range[1],
                row_end: range[2],
                col_end: range[3],
            });
        }
        let data = &mut self.sheets[handle];
        if data.spill.set_blockers(blockers) {
            data.formulas.mark_all_dirty();
        }
        true
    }

    pub fn spill_anchor_row(&self, sheet: u32, row: usize, column: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        cell_key(row, column)
            .and_then(|cell| self.sheets.get(handle.index())?.spill.owner(cell))
            .map_or(u32::MAX, |anchor| anchor.0)
    }

    pub fn spill_anchor_col(&self, sheet: u32, row: usize, column: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        cell_key(row, column)
            .and_then(|cell| self.sheets.get(handle.index())?.spill.owner(cell))
            .map_or(u32::MAX, |anchor| anchor.1)
    }

    pub fn spill_ranges(&self, sheet: u32) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        data.spill
            .installed_ranges()
            .flat_map(|range| [range.anchor.0, range.anchor.1, range.row_end, range.col_end])
            .collect()
    }

    pub fn blocked_spill_ranges(&self, sheet: u32) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        data.spill
            .blocked_ranges()
            .flat_map(|range| [range.anchor.0, range.anchor.1, range.row_end, range.col_end])
            .collect()
    }

    pub fn spill_derived_mask(
        &self,
        sheet: u32,
        row_start: usize,
        row_end: usize,
        columns: &[u32],
    ) -> Vec<u8> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        let clamped_row_start = row_start.min(data.cells.row_count());
        let clamped_row_end = row_end.min(data.cells.row_count());
        let Some(count) = clamped_row_end
            .saturating_sub(clamped_row_start)
            .checked_mul(columns.len())
        else {
            return Vec::new();
        };
        let mut mask = vec![0; count];
        for (col_index, &column) in columns.iter().enumerate() {
            if column as usize >= data.cells.n_cols() {
                continue;
            }
            for row_index in 0..clamped_row_end.saturating_sub(clamped_row_start) {
                let cell = ((clamped_row_start + row_index) as u32, column);
                let spilled_into = data.spill.owner(cell).is_some_and(|anchor| anchor != cell);
                mask[row_index * columns.len() + col_index] = u8::from(spilled_into);
            }
        }
        mask
    }
}

impl CellStore {
    /// The sheets that are too small for a spill with nothing in its way: the handle of each, and
    /// the rows and columns it needs. A spill that needs more than a sheet can have is left out, and
    /// so is a sheet whose rows are still loading.
    #[must_use]
    pub fn sheets_without_room(&self) -> Vec<u32> {
        let mut needed = Vec::new();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if data.spill.is_empty() || !data.cells.is_fully_loaded() {
                continue;
            }

            let size = (data.cells.row_count(), data.cells.n_cols());
            let larger = data.size_with_spills(|rows, columns| {
                // A sheet counts its cells, rows times columns, in a `u32`.
                let (height, width) = (u32_from_usize(rows), u32_from_usize(columns));
                height <= SHEET_ROWS && width <= SHEET_COLS && height.checked_mul(width).is_some()
            });
            if larger != size {
                let (rows, columns) = larger;
                needed.extend([sheet.raw(), u32_from_usize(rows), u32_from_usize(columns)]);
            }
        }

        needed
    }
}

impl SheetData {
    /// The rows and columns with which the sheet has room for its spills. One is left out when the
    /// size with it doesn't pass `fits`.
    pub(crate) fn size_with_spills(&self, fits: impl Fn(usize, usize) -> bool) -> (usize, usize) {
        let mut size = (self.cells.row_count(), self.cells.n_cols());
        for range in self.spills_without_room() {
            let rows = size.0.max(usize_from_u32(range.row_end) + 1);
            let columns = size.1.max(usize_from_u32(range.col_end) + 1);
            if fits(rows, columns) {
                size = (rows, columns);
            }
        }

        size
    }

    /// The spills that run past the sheet's end and have nothing in their way up to there, row by
    /// row. With enough rows and columns more, each of them fits.
    pub(crate) fn spills_without_room(&self) -> Vec<SpillRange> {
        let (rows, columns) = (self.cells.row_count(), self.cells.n_cols());
        let is_past_the_end = |range: &SpillRange| {
            usize_from_u32(range.row_end) >= rows || usize_from_u32(range.col_end) >= columns
        };
        // Excel has no room for the others either.
        let fits_in_excel = |range: &SpillRange| {
            range.row_end < Axis::Row.length() && range.col_end < Axis::Column.length()
        };
        let blocked = self.spill.blocked_ranges();
        let mut found: Vec<_> = blocked
            .filter(|range| {
                is_past_the_end(range) && fits_in_excel(range) && self.is_free_for(*range)
            })
            .collect();
        found.sort_unstable_by_key(|range| range.anchor);
        found
    }

    /// Whether the part of `range` on the sheet is empty but for its first cell.
    fn is_free_for(&self, range: SpillRange) -> bool {
        let rows = (range.anchor.0..=range.row_end)
            .take_while(|row| usize_from_u32(*row) < self.cells.row_count());
        let mut cells = rows.flat_map(|row| {
            (range.anchor.1..=range.col_end)
                .take_while(|column| usize_from_u32(*column) < self.cells.n_cols())
                .map(move |column| (row, column))
        });
        cells.all(|cell| {
            let index = self
                .cells
                .index(usize_from_u32(cell.0), usize_from_u32(cell.1));
            cell == range.anchor
                || (self.cells.source_kind_at(index) == KIND_EMPTY
                    && !self.formulas.contains(cell)
                    && self.spill.owner(cell).is_none())
        })
    }
}
