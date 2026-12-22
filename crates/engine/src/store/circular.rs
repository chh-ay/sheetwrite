//! Circular references: iterative calculation, and the loops a workbook
//! shows while iteration is off.

use super::CellStore;
use crate::eval::IterationLimits;

impl CellStore {
    pub fn set_iterative_calculation(
        &mut self,
        enabled: bool,
        max_iterations: u32,
        max_change: f64,
    ) -> bool {
        let Some(limits) = IterationLimits::new(max_iterations, max_change) else {
            return false;
        };

        let next = enabled.then(|| Box::new(limits));
        if self.iteration == next {
            return true;
        }

        // Which formulas sit on a circular reference is known only to a
        // pass, so every formula recalculates, as in Excel.
        self.iteration = next;
        for sheet in &mut self.sheets {
            sheet.formulas.mark_all_dirty();
        }
        self.keeping_circular_values(Self::recompute_all_sheets);
        true
    }

    pub fn circular_references(&mut self) -> Vec<u32> {
        self.circular_loops()
    }

    pub const fn circular_revision(&self) -> u32 {
        self.circular_revision
    }
}
