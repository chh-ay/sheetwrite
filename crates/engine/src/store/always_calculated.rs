//! The formula cells that Excel calculates always, which the XLSX export
//! marks `ca="1"` as Excel saves them.

use super::CellStore;
use crate::eval::always_calculated_formulas;

impl CellStore {
    pub fn always_calculated_cells(&mut self) -> Vec<u32> {
        let index = self.graph.ensure_index(&self.sheets, &self.formula_slots);
        let through_spills = self.circular.spill_loops().iter();
        let in_loops = self
            .circular
            .formulas()
            .ids()
            .chain(through_spills.flat_map(|known| known.formulas.iter().copied()));
        let formulas =
            always_calculated_formulas(&self.sheets, &self.formula_slots, index, in_loops);
        let mut cells = Vec::with_capacity(formulas.len() * 3);
        for key in formulas.keys(&self.formula_slots) {
            cells.extend([key.sheet.raw(), key.row, key.column]);
        }
        cells
    }
}
