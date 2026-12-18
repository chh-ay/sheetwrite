//! Circular references: iterative calculation, and the loops a workbook
//! shows while iteration is off.

use wasm_bindgen::prelude::*;

use super::CellStore;
use crate::eval::IterationLimits;

#[wasm_bindgen]
impl CellStore {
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

    /// The circular references of the workbook while iteration is off, as
    /// one run per loop: its cell count, then each cell's sheet, row and
    /// column, in row-major order. Empty when no formula shows one.
    #[wasm_bindgen(js_name = circularReferences)]
    pub fn circular_references(&mut self) -> Vec<u32> {
        let mut runs = Vec::new();
        for cells in self.circular_loops() {
            runs.push(u32::try_from(cells.len()).unwrap_or(u32::MAX));
            for cell in cells {
                runs.extend([cell.sheet.raw(), cell.row, cell.column]);
            }
        }
        runs
    }

    /// Changes each time a formula starts or stops showing a circular
    /// reference, so the host reads [`Self::circular_references`] only then.
    #[wasm_bindgen(js_name = circularRevision)]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn circular_revision(&self) -> u32 {
        self.circular_revision
    }
}
