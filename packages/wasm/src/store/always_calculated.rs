//! The formula cells that Excel calculates always, which the XLSX export
//! marks `ca="1"` as Excel saves them.

use wasm_bindgen::prelude::*;

use super::CellStore;
use crate::eval::always_calculated_formulas;

#[wasm_bindgen]
impl CellStore {
    /// The cells of the formulas that Excel calculates whenever it
    /// calculates: every volatile formula (NOW, RAND, OFFSET, INDIRECT and
    /// the others), every member of a circular reference, and every formula
    /// that reads one of them, directly or through other formulas. Packed
    /// `[sheet, row, col]` triples, in no particular order. One walk of the
    /// dependency graph from those formulas, for the whole workbook.
    #[wasm_bindgen(js_name = alwaysCalculatedCells)]
    pub fn always_calculated_cells(&mut self) -> Vec<u32> {
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let formulas = always_calculated_formulas(&self.sheets, &self.formula_slots, index);
        let mut cells = Vec::with_capacity(formulas.len() * 3);
        for key in formulas.keys(&self.formula_slots) {
            cells.extend([key.sheet, key.row, key.col]);
        }
        cells
    }
}

#[cfg(test)]
mod tests {
    use crate::store::CellStore;

    /// The cells of `sheet` that `alwaysCalculatedCells` lists, as `(row, col)`, sorted.
    fn listed(store: &mut CellStore, sheet: usize) -> Vec<(u32, u32)> {
        let sheet = u32::try_from(sheet).expect("a test sheet index fits u32");
        let mut cells: Vec<(u32, u32)> = store
            .always_calculated_cells()
            .chunks_exact(3)
            .filter(|cell| cell[0] == sheet)
            .map(|cell| (cell[1], cell[2]))
            .collect();
        cells.sort_unstable();
        cells
    }

    #[test]
    fn volatile_and_circular_formulas_and_their_readers_are_calculated_always() {
        // The workbook Excel 16.0.20625 saved with `ca="1"` on every cell but
        // A7 of Sheet1 and A2 of Sheet2.
        let mut store = CellStore::new();
        let first = store.add_sheet(2, 8);
        let second = store.add_sheet(1, 2);
        assert!(store.set_sheet_name(first, "s1", "Sheet1"));
        assert!(store.set_sheet_name(second, "s2", "Sheet2"));
        for (row, source) in [
            "=A1+1",
            "=A1+5",
            "=RAND()",
            "=A3*2",
            "=A4+1",
            "=SUM(A3:A5)",
            "=B1+1",
        ]
        .into_iter()
        .enumerate()
        {
            store.set_formula(first, row, 0, source, 0);
        }
        store.set_number(first, 0, 1, 3.0, 0);
        store.set_formula(second, 0, 0, "=Sheet1!A4+1", 0);
        store.set_formula(second, 1, 0, "=Sheet1!B1+1", 0);
        store.commit_sources();

        assert_eq!(
            listed(&mut store, first),
            [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]
        );
        assert_eq!(listed(&mut store, second), [(0, 0)]);
    }

    #[test]
    fn a_workbook_without_volatile_or_circular_formulas_lists_nothing() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 2);
        store.set_number(sheet, 0, 0, 1.0, 0);
        store.set_formula(sheet, 1, 0, "=A1*2", 0);
        store.commit_sources();
        assert!(store.always_calculated_cells().is_empty());
    }
}
