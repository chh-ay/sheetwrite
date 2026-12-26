//! Engine families: code that the release build moves out of the primary
//! module with `wasm-split`, one secondary module per family.
//!
//! A family's code runs only while its module is resident. The engine asks
//! before every call into a family: a family that is not resident records
//! itself in the pending mask and calls the hook of [`on_family_request`], so
//! that the host loads it after the engine call. The formula shows
//! `#GETTING_DATA` until the host marks the family resident and recalculates
//! the formulas that show it.
//!
//! An instance that was not split (tests, the native build) has every family
//! resident from the start. The loader of a split engine clears the mask
//! before the first engine call.

use std::cell::Cell;

use crate::calculate::not_loaded;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// A family's module; its value is its place in `packages/wasm/families.json`, from 0,
/// and its bit in the resident and pending masks.
/// `xlsx` isn't here: only `@sheetwrite/xlsx` calls its exports, and loads the
/// family before it converts, so the engine never asks.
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
    Dax = 12,
    /// `FORECAST.ETS` and its interval, seasonality and statistics.
    Forecast = 13,
    /// The objects a sheet can be shown without, in
    /// `crates/document/src/on_demand_object.rs`.
    /// The engine never asks for 14 (`csv`) and 16 (`search`) itself.
    Objects = 15,
}

impl Module {
    #[expect(
        clippy::as_conversions,
        reason = "a fieldless enum's discriminant needs `as`, and the variants run 0 to 15"
    )]
    pub(crate) const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Tells the host that an engine call needs a family that isn't there.
type TellHost = fn();

thread_local! {
    /// The families whose module is instantiated in this engine instance.
    static RESIDENT: Cell<u32> = const { Cell::new(u32::MAX) };
    /// The families an engine call needed while they were not resident.
    static PENDING: Cell<u32> = const { Cell::new(0) };
    static ON_REQUEST: Cell<Option<TellHost>> = const { Cell::new(None) };
}

/// Whether `module`'s code can run. A family that cannot is recorded as
/// pending, so the loader fetches it, and the formula that asked waits for it.
#[inline]
pub(crate) fn is_resident(module: Module) -> bool {
    let is_loaded = is_loaded(module);
    if !is_loaded {
        request(module);
    }

    is_loaded
}

/// [`is_resident`] without asking for the module.
#[inline]
pub(crate) fn is_loaded(module: Module) -> bool {
    RESIDENT.with(Cell::get) & module.bit() != 0
}

/// Has the loader fetch the module after this engine call.
#[cold]
#[inline(never)]
pub(crate) fn request(module: Module) {
    let pending = PENDING.with(|pending| pending.replace(pending.get() | module.bit()));
    if pending == 0 {
        if let Some(tell_host) = ON_REQUEST.with(Cell::get) {
            tell_host();
        }
    }

    not_loaded::wait();
}

/// Calls `tell_host` when a family is missing, whatever made the engine calculate, and not again
/// before [`take_pending_families`]. It runs inside that engine call, so it must neither call the
/// engine nor fail.
pub fn on_family_request(tell_host: TellHost) {
    ON_REQUEST.with(|hook| hook.set(Some(tell_host)));
}

pub fn set_resident_families(mask: u32) {
    RESIDENT.with(|resident| resident.set(mask));
    PENDING.with(|pending| pending.set(pending.get() & !mask));
}

#[must_use]
pub fn take_pending_families() -> u32 {
    let resident = RESIDENT.with(Cell::get);
    PENDING.with(|pending| pending.replace(0)) & !resident
}

impl CellStore {
    pub fn recalculate_families(&mut self, mask: u32) {
        self.reset_recalculation();
        let mut seeds = Vec::new();
        for (handle, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let keys = not_loaded::waiting_formulas(sheet, &self.formula_slots);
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
