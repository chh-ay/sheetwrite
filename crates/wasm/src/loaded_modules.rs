//! The parts of the engine that load on demand.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

#[wasm_bindgen]
extern "C" {
    /// A function of `scripts/wasm-factory.ts`, beside the glue.
    #[wasm_bindgen(js_name = familyAsked)]
    fn family_asked();
}

/// Sets which families are resident. The loader of a split engine passes the
/// families it instantiated with the primary, before the first other call; from
/// then on the engine calls `familyAsked` when it needs one that isn't there.
/// Only the package's loader calls it, so its type is not published.
#[wasm_bindgen(js_name = setResidentFamilies, skip_typescript)]
pub fn set_resident_families(mask: u32) {
    sheetwrite_engine::host::on_family_request(family_asked);
    sheetwrite_engine::host::set_resident_families(mask)
}

/// Returns and clears the families that engine calls needed while they were
/// not resident, one bit per family. Only the package's loader calls it.
#[wasm_bindgen(js_name = takePendingFamilies, skip_typescript)]
#[must_use]
pub fn take_pending_families() -> u32 {
    sheetwrite_engine::host::take_pending_families()
}

/// Asks for the families that `formula` needs, without calculating it;
/// `families.loadPending()` loads them.
#[wasm_bindgen(js_name = requestCodeOf)]
pub fn request_code_of(formula: &str) {
    sheetwrite_engine::host::request_code_of(formula)
}

/// Records the stack the loader gave the family of bit `bit`: `bottom`
/// up to `top`. Only the package's loader calls it.
#[wasm_bindgen(js_name = setFamilyStack, skip_typescript)]
pub fn set_family_stack(bit: u32, bottom: u32, top: u32) {
    sheetwrite_engine::host::set_family_stack(bit, bottom, top)
}

#[wasm_bindgen]
impl CellStore {
    /// Recalculates the formulas that show `#GETTING_DATA`, and the model
    /// pivots when `mask` holds the DAX family, after the loader made the
    /// families in `mask` resident. Their dependents follow, as after an edit.
    /// A formula that waits for another family asks for it again.
    #[wasm_bindgen(js_name = recalculateFamilies)]
    pub fn recalculate_families(&mut self, mask: u32) {
        self.0.store_for_old_calls().recalculate_families(mask)
    }
}
