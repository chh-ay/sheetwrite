//! Background error checking, the green triangles.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

#[wasm_bindgen]
impl CellStore {
    /// The warning of each cell, row by row: a number of `Warning` in
    /// `crates/engine/src/warnings.rs`, or 0. `rules` has bit `1 << number` for
    /// each rule that is on. `undefined` until the family `warnings` has loaded.
    #[wasm_bindgen(js_name = getWarnings)]
    #[must_use]
    pub fn get_warnings(
        &self,
        sheet: u32,
        rows: &[u32],
        columns: &[u32],
        rules: u32,
    ) -> Option<Vec<u8>> {
        self.0.get_warnings(sheet, rows, columns, rules)
    }

    /// Where the edits since the last call ended the ignoring of warnings, as
    /// `changeObjects` answers; `undefined` for nowhere. New content does that.
    #[wasm_bindgen(js_name = takeEndedIgnoring)]
    pub fn take_ended_ignoring(&mut self) -> Option<String> {
        self.0.take_ended_ignoring()
    }

    /// The text or formula of a cell after a repair, by its number in `Repair` in
    /// `crates/engine/src/warnings/repairs.rs`. `undefined` when it doesn't apply.
    #[wasm_bindgen(js_name = repairedContent)]
    #[must_use]
    pub fn repaired_content(
        &self,
        sheet: u32,
        row: u32,
        column: u32,
        repair: u32,
    ) -> Option<String> {
        self.0.repaired_content(sheet, row, column, repair)
    }

    /// The marked numbers stored as text in `areas`, which holds the corners of
    /// areas. Four numbers for each: row, column, the number, and the place of its
    /// format in `CsvImport.formats`.
    #[wasm_bindgen(js_name = numbersStoredAsText)]
    #[must_use]
    pub fn numbers_stored_as_text(&self, sheet: u32, areas: &[u32], rules: u32) -> Vec<f64> {
        self.0.numbers_stored_as_text(sheet, areas, rules)
    }

    /// The areas of each rule once the warnings shown in `areas` are ignored: the
    /// rule's number, the count of its areas and their corners. No area for a rule
    /// that would have more than the document keeps.
    #[wasm_bindgen(js_name = ignoredAfter)]
    #[must_use]
    pub fn ignored_after(&self, sheet: u32, areas: &[u32], rules: u32) -> Vec<u32> {
        self.0.ignored_after(sheet, areas, rules)
    }

    /// The cells in the way of a formula that can't spill, as corners of areas.
    #[wasm_bindgen(js_name = obstructingCells)]
    #[must_use]
    pub fn obstructing_cells(&self, sheet: u32, row: u32, column: u32) -> Vec<u32> {
        self.0.obstructing_cells(sheet, row, column)
    }
}
