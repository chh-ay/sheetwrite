//! Edits and page loads: their revisions, which rows are loaded and which stay in memory.

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_engine::{PlannedRoom, SpillHolderChange};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

#[wasm_bindgen]
impl CellStore {
    /// Whether `sheet` keeps its cells in paged storage, loaded from the host
    /// on demand.
    #[wasm_bindgen(js_name = isPaged)]
    pub fn is_paged(&self, sheet: u32) -> bool {
        self.0.is_paged(sheet)
    }

    /// `[chunks, loaded cells, dirty cells, clean chunk bytes, fully loaded, dirty bytes]`.
    #[wasm_bindgen(js_name = pagedStats)]
    pub fn paged_stats(&self, sheet: u32) -> Vec<f64> {
        self.0.paged_stats(sheet)
    }

    /// Keeps which cells wait to be saved, until the next call or
    /// `forgetUnsavedCells`.
    #[wasm_bindgen(js_name = keepUnsavedCells)]
    pub fn keep_unsaved_cells(&mut self) {
        self.0.store_for_old_calls().keep_unsaved_cells();
    }

    #[wasm_bindgen(js_name = forgetUnsavedCells)]
    pub fn forget_unsaved_cells(&mut self) {
        self.0.store_for_old_calls().forget_unsaved_cells();
    }

    /// Begins an edit that takes back what a refused one wrote. No limit of unsaved
    /// cells stops it. `commitSources` ends it.
    #[wasm_bindgen(js_name = beginRollback)]
    pub fn begin_rollback(&mut self) {
        self.0.store_for_old_calls().begin_rollback();
    }

    /// After a rollback: the cells of `keepUnsavedCells` wait to be saved, and no others.
    #[wasm_bindgen(js_name = restoreUnsavedCells)]
    pub fn restore_unsaved_cells(&mut self) {
        self.0.store_for_old_calls().restore_unsaved_cells();
    }

    /// Whether the unsaved cells of a transaction fit, without changing anything.
    /// `steps` are the numbers of `crates/engine/src/store/planned_unsaved_cells.rs`,
    /// and `count_max` is the limit of each sheet. Returns nothing when they fit,
    /// `[1, count]` when a sheet would have more, `[2, step]` for a step that moves
    /// lines the sheet doesn't have, and `[3]` for numbers that aren't steps.
    #[wasm_bindgen(js_name = plannedUnsavedCells)]
    pub fn planned_unsaved_cells(&self, steps: &[u32], count_max: usize) -> Vec<u32> {
        match self.0.planned_room(steps, count_max) {
            PlannedRoom::Fits => Vec::new(),
            PlannedRoom::TooMany { unsaved_count } => vec![1, u32_from_usize(unsaved_count)],
            PlannedRoom::OutsideSheet { step } => vec![2, u32_from_usize(step)],
            PlannedRoom::Unreadable => vec![3],
        }
    }

    /// Whether every cell from (`r0`, `c0`) to (`r1`, `c1`), both inclusive, of
    /// `sheet` is loaded. True for a sheet that is not paged; false when the
    /// sheet does not exist.
    #[wasm_bindgen(js_name = rangeFullyLoaded)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
    )]
    pub fn range_fully_loaded(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
    ) -> bool {
        self.0.range_fully_loaded(sheet, r0, c0, r1, c1)
    }

    /// Whether rows `start_row..end_row` of each column in `columns` lie inside
    /// `sheet` and are loaded. True for an empty row range or no columns.
    #[wasm_bindgen(js_name = columnsFullyLoaded)]
    pub fn columns_fully_loaded(
        &self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        columns: &[u32],
    ) -> bool {
        self.0
            .columns_fully_loaded(sheet, start_row, end_row, columns)
    }

    /// Marks the cells in rows `start_row..end_row` and columns
    /// `start_col..end_col` of a paged `sheet` clean, keeping their values.
    #[wasm_bindgen(js_name = markRangeClean)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
    )]
    pub fn mark_range_clean(
        &mut self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        start_col: usize,
        end_col: usize,
    ) {
        self.0
            .store_for_old_calls()
            .mark_range_clean(sheet, start_row, end_row, start_col, end_col)
    }

    /// Marks every cell that `revision` still owns clean, once the host has
    /// stored that revision. Revision 0 does nothing.
    #[wasm_bindgen(js_name = acknowledgeRevision)]
    pub fn acknowledge_revision(&mut self, revision: u64) {
        self.0.store_for_old_calls().acknowledge_revision(revision)
    }

    /// Replaces transient read protection without changing viewport pins.
    /// Nonempty `rows` are backing row IDs; otherwise `[start_row, end_row)` is used.
    #[wasm_bindgen(js_name = pinReadWindow)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet, row band and pinned cells as plain arguments, without building an object per call"
    )]
    pub fn pin_read_window(
        &mut self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        rows: &[u32],
        columns: &[u32],
    ) {
        self.0
            .store_for_old_calls()
            .pin_read_window(sheet, start_row, end_row, rows, columns)
    }

    /// Replaces viewport-owned protection independently of transient read pins.
    #[wasm_bindgen(js_name = pinViewportBands)]
    pub fn pin_viewport_bands(&mut self, sheet: u32, bands: &[u32]) {
        self.0
            .store_for_old_calls()
            .pin_viewport_bands(sheet, bands)
    }

    /// Starts a local edit and returns its revision. Cells it changes stay
    /// dirty under that revision until `acknowledgeRevision`; `commitSources`
    /// ends the edit.
    #[wasm_bindgen(js_name = beginMutation)]
    pub fn begin_mutation(&mut self) -> u64 {
        self.0.store_for_old_calls().begin_mutation()
    }

    /// Starts an undo or redo and returns its revision, as `beginMutation` does for an
    /// edit. No limit of unsaved cells stops it.
    #[wasm_bindgen(js_name = beginHistoryStep)]
    pub fn begin_history_step(&mut self) -> u64 {
        self.0.store_for_old_calls().begin_history_step()
    }

    /// Starts loading a page from the host. Until `commitSources`, writes are
    /// stored values, not local edits, so they don't become dirty.
    #[wasm_bindgen(js_name = beginPageLoad)]
    pub fn begin_page_load(&mut self) {
        self.0.store_for_old_calls().begin_page_load()
    }

    /// Starts applying edits another client committed. As in a page load,
    /// writes are stored values and keep cells with an unacknowledged edit;
    /// unlike a page load, they recalculate only the formulas that read them,
    /// as local edits do.
    ///
    /// @internal
    #[wasm_bindgen(js_name = beginRemoteLoad)]
    pub fn begin_remote_load(&mut self) {
        self.0.store_for_old_calls().begin_peer_edit()
    }

    /// Commit staged user or host sources. Admission metadata must be staged
    /// before this barrier; derived values and string roots are complete on return.
    /// It ends the edit that `beginMutation`, `beginPageLoad` or
    /// `beginRemoteLoad` started.
    ///
    /// Returns [`Self::recalculated_rect_count`] for the commit, so a chart
    /// tracker learns whether there is a report without another call.
    ///
    /// `own_edit` is for a new edit made here, not one that comes from someone else,
    /// is undone, redone or loaded. A spill then keeps the cells it holds, as in
    /// Excel, even when another one that wants them starts earlier in the sheet.
    #[wasm_bindgen(js_name = commitSources)]
    pub fn commit_sources(&mut self, own_edit: Option<bool>) -> i32 {
        if own_edit == Some(true) {
            self.0.store_for_old_calls().commit_own_edit()
        } else {
            self.0.store_for_old_calls().commit_sources()
        }
    }

    /// The marks that the last own edit has to set or remove, so that
    /// everyone who gets the edit sees the same spills. Four numbers each: sheet,
    /// row, column, and 1 to set the mark or 0. `undefined` when there are none.
    ///
    /// @internal
    #[wasm_bindgen(js_name = takeSpillHolderChanges)]
    pub fn take_spill_holder_changes(&mut self) -> Option<Vec<u32>> {
        let changes = self.0.store_for_old_calls().take_spill_holder_changes();
        let numbers = changes.iter().flat_map(|&change| {
            let (cell, is_set) = match change {
                SpillHolderChange::Mark(cell) => (cell, 1),
                SpillHolderChange::RemoveMark(cell) => (cell, 0),
            };
            [cell.sheet.raw(), cell.row, cell.column, is_set]
        });
        (!changes.is_empty()).then(|| numbers.collect())
    }

    /// Whether a source rectangle can replace its spill cells without cutting
    /// an installed spill away from its anchor. No owner window crosses WASM.
    #[wasm_bindgen(js_name = admitSourceRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
    )]
    pub fn admit_source_range(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
    ) -> bool {
        self.0.admit_source_range(sheet, r0, c0, r1, c1)
    }

    /// Loaded row runs of one column inside `start_row..end_row`, as flat
    /// `[start, end)` pairs in ascending, disjoint order.
    ///
    /// A row belongs to a run only when [`Self::columns_fully_loaded`] would
    /// report it loaded, so a caller can reconcile a whole column with one call
    /// instead of probing the band row by row. Rows outside the sheet and empty
    /// requests produce no pairs.
    #[wasm_bindgen(js_name = loadedSpans)]
    pub fn loaded_spans(
        &self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        column: u32,
    ) -> Vec<u32> {
        self.0.loaded_spans(sheet, start_row, end_row, column)
    }

    /// Row runs of one column inside `start_row..end_row` that a page or an edit is known to have
    /// brought, as flat `[start, end)` pairs in ascending order. A blank cell of a sheet that is
    /// not paged is in no run: the engine cannot tell it from one that was never loaded.
    #[wasm_bindgen(js_name = readSpans)]
    pub fn read_spans(
        &self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        column: usize,
    ) -> Vec<u32> {
        self.0.read_spans(sheet, start_row, end_row, column)
    }

    /// Undoes the loaded state a rolled-back write gave cells no page had brought.
    #[wasm_bindgen(js_name = unloadRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers"
    )]
    pub fn unload_range(&mut self, sheet: u32, r0: usize, c0: usize, r1: usize, c1: usize) {
        self.0
            .store_for_old_calls()
            .unload_range(sheet, r0, c0, r1, c1)
    }
}
