//! Columnar cell store for Sheetwrite, resident in WASM linear memory.
//!
//! Layout decisions:
//! - Values are stored **column-major** (each column is a contiguous run) so
//!   whole-column scans (sort/filter/aggregate) stay cache-local.
//! - A source cell is a tagged scalar: empty, number (`f64`), interned string,
//!   boolean, error, or formula. Strings are dictionary-encoded in a per-store
//!   pool; the cell payload holds the pool ID rather than a heap allocation.
//! - Styles are *not* held here as objects; the host owns the small style
//!   dictionary and the store keeps only a `u32` style id per cell. That keeps
//!   the large per-cell array in linear memory and the tiny dictionary in JS.
//! - Render-window reads cross the boundary in bulk (`get_window`) and return
//!   one packed fixed-width payload plus window-local formula-error strings.

/// Fails the build when a hot type changes size. Every cell value, AST node,
/// page record and slot of these types lives in a large buffer, so a layout
/// regression costs memory and cache misses everywhere; measure a change,
/// then update the number. The two-target form covers types that hold a
/// pointer, which is 4 bytes on wasm32 and 8 on native targets.
macro_rules! assert_size {
    ($type:ty, $bytes:expr) => {
        const _: () = assert!(
            std::mem::size_of::<$type>() == $bytes,
            concat!(
                stringify!($type),
                " changed size: measure, then update this number"
            )
        );
    };
    ($type:ty, wasm32: $wasm32:expr, native: $native:expr) => {
        #[cfg(target_arch = "wasm32")]
        assert_size!($type, $wasm32);
        #[cfg(not(target_arch = "wasm32"))]
        assert_size!($type, $native);
    };
}

mod calc;
mod cell_move;
mod cells;
mod clock;
mod convert;
#[cfg(feature = "analysis")]
mod data_model;
#[cfg(feature = "analysis")]
mod dax;
mod derived;
mod eval;
#[cfg(feature = "analysis")]
mod families;
mod float_text;
mod formula_reads;
mod formula_rewrite;
mod formula_slots;
mod formula_tokens;
mod formula_xlsx;
mod graph;
#[cfg(target_arch = "wasm32")]
mod javascript;
mod memory;
mod permute;
#[cfg(feature = "analysis")]
mod pivot;
mod query;
mod row_order;
mod row_visibility;
mod sheet;
mod sheet_handle;
mod slab_id;
mod sort_text;
mod sorting;
mod spill;
#[cfg(feature = "analysis")]
mod stack;
mod store;
mod tables;
mod transfer;
mod types;
mod window;

#[cfg(test)]
mod cell_move_tests;
#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod formula_rewrite_tests;
#[cfg(test)]
mod formula_tokens_tests;
#[cfg(test)]
mod permute_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;

pub use clock::ChosenClock;
pub use clock::Clock;
pub use clock::ClockConflict;
pub use clock::SYSTEM_CLOCK;
#[cfg(feature = "host-functions")]
pub use eval::custom::CustomArgument;
#[cfg(feature = "host-functions")]
pub use eval::custom::CustomCallOrigin;
#[cfg(feature = "host-functions")]
pub use eval::custom::CustomFunction;
#[cfg(feature = "host-functions")]
pub use eval::custom::CustomImplementation;
#[cfg(feature = "analysis")]
pub use families::{set_resident_families, take_pending_families};
pub use formula_tokens::{check_formula_syntax, formula_tokens, FormulaSyntaxError};
pub use formula_xlsx::{convert_xlsx_formulas, export_xlsx_formulas, xlsx_array_formulas};
pub use query::distinct::DistinctColumn;
pub use sheet_handle::SheetHandle;
#[cfg(feature = "analysis")]
pub use stack::set_family_stack;
#[cfg(feature = "analysis")]
pub use store::pivots::{PivotFields, PivotOutput};
pub use store::range_transfer::{RangeSnapshot, SourceSnapshot};
pub use store::{CellOut, CellSnapshot, CellStore};
pub use transfer::TransferSource;
pub use types::CellKey;
pub use types::FormulaError;
pub use types::Value;
pub use window::WindowView;

/// Names the engine accepts.
/// @enginePublic The formula contract checks the engine's names against the function inventory.
#[cfg(feature = "analysis")]
#[wasm_bindgen::prelude::wasm_bindgen(
    js_name = functionNames,
    return_description = "Every name once, sorted."
)]
#[must_use]
pub fn function_names() -> Vec<String> {
    calc::function_names()
}

#[cfg(test)]
pub(crate) use sheet::*;
#[cfg(test)]
pub(crate) use types::*;
