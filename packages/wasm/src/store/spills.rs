//! The spill queries and settings the host reads and writes: the merge and
//! protection ranges a spill may not cover, each cell's spill owner, the
//! installed spills, and the mask of derived spill cells for a window.

use super::*;

#[wasm_bindgen]
impl CellStore {
    /// Replace the host-owned merge/protection collision ranges. Packed as
    /// `[row_start, col_start, row_end, col_end, ...]`; invalid input fails
    /// without weakening the old gate.
    #[wasm_bindgen(js_name = setSpillBlockers)]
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

    /// Stable spill owner row, or `u32::MAX` when the cell is not part of a
    /// materialized spill; the column comes from `spillAnchorCol`.
    #[wasm_bindgen(js_name = spillAnchorRow)]
    pub fn spill_anchor_row(&self, sheet: u32, row: usize, column: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        cell_key(row, column)
            .and_then(|cell| self.sheets.get(handle.index())?.spill.owner(cell))
            .map_or(u32::MAX, |anchor| anchor.0)
    }

    /// Stable spill owner column, or `u32::MAX` when the cell is not part of
    /// a materialized spill; the row comes from `spillAnchorRow`.
    #[wasm_bindgen(js_name = spillAnchorCol)]
    pub fn spill_anchor_col(&self, sheet: u32, row: usize, column: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        cell_key(row, column)
            .and_then(|cell| self.sheets.get(handle.index())?.spill.owner(cell))
            .map_or(u32::MAX, |anchor| anchor.1)
    }

    /// `[row, column, row_end, col_end]` of each installed spill on `sheet`, the
    /// anchor's row and column first; empty for an unknown sheet. An XLSX
    /// export writes each one as a dynamic array with its values.
    #[wasm_bindgen(js_name = spillRanges)]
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

    /// `[row, column, row_end, col_end]` of each spill on `sheet` that something
    /// blocks, as `spillRanges` lists installed ones: the range its anchor
    /// would cover, which can run past the sheet's edge. An XLSX export keeps
    /// its size beside the anchor's `#SPILL!`, as Excel does.
    #[wasm_bindgen(js_name = blockedSpillRanges)]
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

    /// Row-major mask aligned with render-window layout; `1` marks a derived
    /// spill cell and deliberately excludes the anchor.
    #[wasm_bindgen(js_name = spillDerivedMask)]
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
