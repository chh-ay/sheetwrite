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
}
