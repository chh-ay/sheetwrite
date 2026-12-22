//! Engine families: code that the release build moves out of the primary
//! module with `wasm-split`, one secondary module per family.
//!
//! A family's code runs only while its module is resident. The engine asks
//! before every call into a family: a family that is not resident records
//! itself in the pending mask, which the loader reads after engine calls to
//! fetch it, and the formula shows `#GETTING_DATA` until the loader marks the
//! family resident and recalculates the formulas that call it.
//!
//! An instance that was not split (tests, the native build) has every family
//! resident from the start. The loader of a split engine clears the mask
//! before the first engine call.

use std::cell::Cell;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::store::CellStore;
use crate::types::FORMULA_RECURSION_LIMIT;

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
/// pending, so the loader fetches it.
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
    /// Recalculates the formulas that call a family in `mask`, and the model
    /// pivots when `mask` holds the DAX family, after the loader made those
    /// families resident. Their dependents follow, as after an edit.
    #[wasm_bindgen(js_name = recalculateFamilies)]
    pub fn recalculate_families(&mut self, mask: u32) {
        self.reset_recalculation();
        let mut seeds = Vec::new();
        for (handle, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let names = NameScope::new(&self.bindings, handle);
            let keys: Vec<_> = sheet
                .formulas
                .iter(&self.formula_slots)
                .filter_map(|(key, entry)| {
                    entry
                        .ast
                        .as_ref()
                        .is_some_and(|ast| calls_family(ast, mask, names, 0))
                        .then_some(key)
                })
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

/// Whether `ast`, or the formula of a defined name it reads, calls a
/// function of a family in `mask`. A walk deeper than formulas may nest
/// answers yes, so a recursive name recalculates instead of being missed.
fn calls_family(ast: &Ast, mask: u32, names: NameScope<'_>, depth: usize) -> bool {
    if depth > FORMULA_RECURSION_LIMIT {
        return true;
    }
    if let Ast::Func(func, ..) = ast {
        let module = if let Func::Analysis(id) = func {
            Some(crate::eval::analysis::module(*id))
        } else {
            builtin_family(*func)
        };
        if module.is_some_and(|family| family.bit() & mask != 0) {
            return true;
        }
    }
    if let Ast::DefinedName(id, _) = ast {
        return names
            .read(*id)
            .formula()
            .is_some_and(|expression| calls_family(expression, mask, names, depth + 1));
    }
    ast.any_child(&mut |child| calls_family(child, mask, names, depth + 1))
}

/// The family whose module holds a built-in's code, for the built-ins that
/// `wasm-split` moves out of the primary: no measured workload or first-load
/// profile calls them. The branching built-ins are listed for their array
/// path only; a family's arrival recalculates every formula that names one,
/// which also covers the formulas that hid `#GETTING_DATA` behind `IFERROR`.
const fn builtin_family(func: Func) -> Option<Module> {
    if matches!(
        func,
        Func::Transpose
            | Func::ChooseCols
            | Func::ChooseRows
            | Func::TrimRange
            | Func::If
            | Func::IfError
            | Func::IfNa
            | Func::Ifs
            | Func::Switch
            | Func::Choose
    ) {
        return Some(Module::Array);
    }
    if matches!(
        func,
        Func::Sin
            | Func::Cos
            | Func::Tan
            | Func::Cot
            | Func::Csc
            | Func::Sec
            | Func::Asin
            | Func::Acos
            | Func::Atan
            | Func::Atan2
            | Func::Acot
            | Func::Sinh
            | Func::Cosh
            | Func::Tanh
            | Func::Coth
            | Func::Csch
            | Func::Sech
            | Func::Asinh
            | Func::Acosh
            | Func::Atanh
            | Func::Acoth
            | Func::Degrees
            | Func::Radians
            | Func::Roman
            | Func::Arabic
            | Func::Base
            | Func::Decimal
    ) {
        Some(Module::Math)
    } else {
        None
    }
}
