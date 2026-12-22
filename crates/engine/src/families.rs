//! Engine families: code that the release build moves out of the primary
//! module with `wasm-split`, one secondary module per family.
//!
//! A family's code runs only while its module is resident. The engine asks
//! before every call into a family: a family that is not resident records
//! itself in the pending mask, which the loader reads after engine calls to
//! fetch it, and the formula shows `#GETTING_DATA` until the loader marks the
//! family resident and recalculates the formulas that show it.
//!
//! An instance that was not split (tests, the native build) has every family
//! resident from the start. The loader of a split engine clears the mask
//! before the first engine call.

use std::cell::Cell;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::eval::not_loaded;
use crate::sheet::formula_error_with_entry;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::FormulaError;

/// A family's module; its value is its bit in the resident and pending masks.
/// Bit 10 is the XLSX formula conversion, whose exports only `@sheetwrite/xlsx`
/// calls; it loads that family before it converts, so the engine never asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Module {
    Stats = 0,
    Finance = 1,
    Engineering = 2,
    Math = 3,
    Array = 4,
    Lambda = 5,
    Text = 6,
    Dates = 7,
    Database = 8,
    Pivot = 9,
    /// DAX: the measures of model pivots.
    Dax = 13,
    /// `FORECAST.ETS` and its interval, seasonality and statistics.
    Forecast = 14,
}

impl Module {
    #[expect(
        clippy::as_conversions,
        reason = "a fieldless enum's discriminant needs `as`, and the variants run 0 to 14"
    )]
    pub(crate) const fn bit(self) -> u32 {
        1 << self as u32
    }
}

thread_local! {
    /// The families whose module is instantiated in this engine instance.
    static RESIDENT: Cell<u32> = const { Cell::new(u32::MAX) };
    /// The families an engine call needed while they were not resident.
    static PENDING: Cell<u32> = const { Cell::new(0) };
}

/// Whether `module`'s code can run. A family that cannot is recorded as
/// pending, so the loader fetches it, and the formula that asked waits for it.
#[inline]
pub(crate) fn is_resident(module: Module) -> bool {
    if RESIDENT.with(Cell::get) & module.bit() != 0 {
        return true;
    }
    note_pending(module);
    false
}

#[cold]
#[inline(never)]
fn note_pending(module: Module) {
    PENDING.with(|pending| pending.set(pending.get() | module.bit()));
    not_loaded::wait();
}

/// Sets which families are resident. The loader of a split engine passes the
/// families it instantiated with the primary, before the first other call.
/// Only the package's loader calls it, so its type is not published.
#[wasm_bindgen(js_name = setResidentFamilies, skip_typescript)]
pub fn set_resident_families(mask: u32) {
    RESIDENT.with(|resident| resident.set(mask));
    PENDING.with(|pending| pending.set(pending.get() & !mask));
}

/// Returns and clears the families that engine calls needed while they were
/// not resident, one bit per family. Only the package's loader calls it.
#[wasm_bindgen(js_name = takePendingFamilies, skip_typescript)]
#[must_use]
pub fn take_pending_families() -> u32 {
    let resident = RESIDENT.with(Cell::get);
    PENDING.with(|pending| pending.replace(0)) & !resident
}

#[wasm_bindgen]
impl CellStore {
    /// Recalculates the formulas that show `#GETTING_DATA`, and the model
    /// pivots when `mask` holds the DAX family, after the loader made the
    /// families in `mask` resident. Their dependents follow, as after an edit.
    /// A formula that waits for another family asks for it again.
    #[wasm_bindgen(js_name = recalculateFamilies)]
    pub fn recalculate_families(&mut self, mask: u32) {
        self.reset_recalculation();
        let mut seeds = Vec::new();
        for (handle, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let keys: Vec<_> = sheet
                .formulas
                .iter(&self.formula_slots)
                .filter(|&(key, entry)| {
                    formula_error_with_entry(sheet, key, Some(entry)) == Some(FormulaError::Loading)
                })
                .map(|(key, _)| key)
                .collect();
            if !keys.is_empty() {
                sheet.formulas.mark_cells_dirty(keys);
                seeds.push(handle);
            }
        }
        self.keeping_circular_values(|store| store.recompute_seed_sheets(&seeds));
        if mask & Module::Dax.bit() != 0 && self.invalidate_model_pivots() {
            self.settle_pivots();
        }
    }
}
