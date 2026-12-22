//! Recalculation: what changed, circular references and spilled arrays.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

#[wasm_bindgen]
impl CellStore {
    /// Explicit volatile barrier. `serial` is a UTC spreadsheet serial using
    /// the 1899-12-30 epoch. Only volatile formulas and their dependents
    /// recalculate: formulas that call TODAY, NOW, RAND, RANDBETWEEN, RANDARRAY,
    /// OFFSET, INDIRECT, SHEET, SHEETS, INFO or a host function registered as
    /// volatile. TODAY and NOW use `serial` instead of the clock. Later
    /// recalculations read the clock.
    #[wasm_bindgen(js_name = recomputeVolatile)]
    pub fn recompute_volatile(&mut self, serial: f64) -> bool {
        self.0.recompute_volatile(serial)
    }

    /// Recompute formulas affected by cells changed since the last call.
    ///
    /// The pass first grows the dirty cell set through formula read-sets to find
    /// all dependent formulas. It then evaluates only those formulas, using a
    /// per-pass memo table to reuse formula results across dependent reads.
    #[wasm_bindgen(js_name = recompute)]
    pub fn recompute(&mut self, sheet: u32) {
        self.0.recompute(sheet)
    }

    /// The cells of the formulas that Excel calculates whenever it
    /// calculates: every volatile formula (NOW, RAND, OFFSET, INDIRECT and
    /// the others), every member of a circular reference, every formula
    /// whose spill something blocks, and every formula that reads one of
    /// them, directly or through other formulas. Packed `[sheet, row, column]`
    /// triples, in no particular order. One walk of the dependency graph from
    /// those formulas, for the whole workbook.
    #[wasm_bindgen(js_name = alwaysCalculatedCells)]
    pub fn always_calculated_cells(&mut self) -> Vec<u32> {
        self.0.always_calculated_cells()
    }

    /// Turns iterative calculation on or off with Excel's limits: at most
    /// `max_iterations` (1 to 32,767) passes over each circular reference,
    /// stopping once no member changes by more than `max_change` (finite, not
    /// negative). Rejects limits outside those ranges. Recalculates every
    /// formula when the setting changes.
    #[wasm_bindgen(js_name = setIterativeCalculation)]
    pub fn set_iterative_calculation(
        &mut self,
        enabled: bool,
        max_iterations: u32,
        max_change: f64,
    ) -> bool {
        self.0
            .set_iterative_calculation(enabled, max_iterations, max_change)
    }

    /// The circular references of the workbook while iteration is off, as
    /// one run per loop: its cell count, then each cell's sheet, row and
    /// column, in row-major order. Empty when no formula shows one.
    #[wasm_bindgen(js_name = circularReferences)]
    pub fn circular_references(&mut self) -> Vec<u32> {
        self.0.circular_references()
    }

    /// Changes each time a formula starts or stops showing a circular
    /// reference, so the host reads [`Self::circular_references`] only then.
    #[wasm_bindgen(js_name = circularRevision)]
    pub fn circular_revision(&self) -> u32 {
        self.0.circular_revision()
    }

    /// Enable bounded recalculation reporting while a chart tracker is attached.
    /// Disabling releases its storage. Enabling starts with an empty report.
    #[wasm_bindgen(js_name = setRecalculationTracking)]
    pub fn set_recalculation_tracking(&mut self, enabled: bool) {
        self.0.set_recalculation_tracking(enabled)
    }

    /// Rectangles waiting in the report: `-1` when tracking is off or the
    /// report overflowed (refresh conservatively), otherwise the count. Core
    /// asks this first so a commit with nothing to report crosses no array.
    #[wasm_bindgen(js_name = recalculatedRectCount)]
    #[must_use]
    pub fn recalculated_rect_count(&self) -> i32 {
        self.0.recalculated_rect_count()
    }

    /// Take `[sheet, row_start, row_end, col_start, col_end]` half-open rectangles
    /// accumulated since `beginMutation`, standalone `recompute` or `recomputeVolatile`.
    /// Includes selected formulas (even when their value stayed equal), changed
    /// spill/pivot cells and dirty source seeds, which also hold detached spill cells.
    /// Empty after overflow or with tracking off; check `recalculatedRectCount` first.
    /// Taking clears the report but retains its capacity for the next commit.
    #[wasm_bindgen(js_name = recalculatedRects)]
    pub fn recalculated_rects(&mut self) -> Vec<u32> {
        self.0.recalculated_rects()
    }

    /// Replace the host-owned merge/protection collision ranges. Packed as
    /// `[row_start, col_start, row_end, col_end, ...]`; invalid input fails
    /// without weakening the old gate.
    #[wasm_bindgen(js_name = setSpillBlockers)]
    pub fn set_spill_blockers(&mut self, sheet: u32, bounds: &[u32]) -> bool {
        self.0.set_spill_blockers(sheet, bounds)
    }

    /// Stable spill owner row, or `u32::MAX` when the cell is not part of a
    /// materialized spill; the column comes from `spillAnchorCol`.
    #[wasm_bindgen(js_name = spillAnchorRow)]
    pub fn spill_anchor_row(&self, sheet: u32, row: usize, column: usize) -> u32 {
        self.0.spill_anchor_row(sheet, row, column)
    }

    /// Stable spill owner column, or `u32::MAX` when the cell is not part of
    /// a materialized spill; the row comes from `spillAnchorRow`.
    #[wasm_bindgen(js_name = spillAnchorCol)]
    pub fn spill_anchor_col(&self, sheet: u32, row: usize, column: usize) -> u32 {
        self.0.spill_anchor_col(sheet, row, column)
    }

    /// `[row, column, row_end, col_end]` of each installed spill on `sheet`, the
    /// anchor's row and column first; empty for an unknown sheet. An XLSX
    /// export writes each one as a dynamic array with its values.
    #[wasm_bindgen(js_name = spillRanges)]
    pub fn spill_ranges(&self, sheet: u32) -> Vec<u32> {
        self.0.spill_ranges(sheet)
    }

    /// `[row, column, row_end, col_end]` of each spill on `sheet` that something
    /// blocks, as `spillRanges` lists installed ones: the range its anchor
    /// would cover, which can run past the sheet's edge. An XLSX export keeps
    /// its size beside the anchor's `#SPILL!`, as Excel does.
    #[wasm_bindgen(js_name = blockedSpillRanges)]
    pub fn blocked_spill_ranges(&self, sheet: u32) -> Vec<u32> {
        self.0.blocked_spill_ranges(sheet)
    }

    /// Make the formula in a cell an array formula, as Ctrl+Shift+Enter does: its result fills
    /// exactly `rows` × `columns` cells from there on and never spills. Writing the cell's formula
    /// again takes the area away. Recalculate afterwards.
    #[wasm_bindgen(
        js_name = setArrayArea,
        return_description = "`false`, changing nothing, when the cell has no formula or the area does not fit on the sheet."
    )]
    pub fn set_array_area(
        &mut self,
        sheet: u32,
        row: usize,
        column: usize,
        rows: u32,
        columns: u32,
    ) -> bool {
        self.0.set_array_area(sheet, row, column, rows, columns)
    }

    /// The sheet's array formulas that were entered with Ctrl+Shift+Enter (`setArrayArea`).
    #[wasm_bindgen(
        js_name = arrayAreas,
        return_description = "First row, first column, last row and last column of each; empty on most sheets."
    )]
    #[must_use]
    pub fn array_areas(&self, sheet: u32) -> Vec<u32> {
        self.0.array_areas(sheet)
    }

    /// Find an array formula over several cells that an edit would change only in part, which Excel
    /// refuses.
    #[wasm_bindgen(
        js_name = partlyEditedArray,
        return_description = "The array's first row, first column, last row and last column; empty when the edit is allowed."
    )]
    #[must_use]
    pub fn partly_edited_array(
        &self,
        sheet: u32,
        #[wasm_bindgen(
            param_description = "The edited areas: first row, first column, last row and last column of each, one after the other."
        )]
        edited: &[u32],
    ) -> Vec<u32> {
        self.0.partly_edited_array(sheet, edited)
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
        self.0
            .spill_derived_mask(sheet, row_start, row_end, columns)
    }
}
