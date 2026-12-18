//! The formula cells that Excel calculates always, which the XLSX export
//! marks `ca="1"` as Excel saves them.

use wasm_bindgen::prelude::*;

use super::CellStore;
use crate::eval::always_calculated_formulas;

#[wasm_bindgen]
impl CellStore {
    /// The cells of the formulas that Excel calculates whenever it
    /// calculates: every volatile formula (NOW, RAND, OFFSET, INDIRECT and
    /// the others), every member of a circular reference, every formula
    /// whose spill something blocks, and every formula that reads one of
    /// them, directly or through other formulas. Packed `[sheet, row, column]`
    /// triples, in no particular order. One walk of the dependency graph from
    /// those formulas, for the whole workbook.
    #[wasm_bindgen(js_name = alwaysCalculatedCells)]
    pub fn always_calculated_cells(&mut self) -> Vec<u32> {
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let formulas = always_calculated_formulas(&self.sheets, &self.formula_slots, index);
        let mut cells = Vec::with_capacity(formulas.len() * 3);
        for key in formulas.keys(&self.formula_slots) {
            cells.extend([key.sheet.raw(), key.row, key.column]);
        }
        cells
    }
}
