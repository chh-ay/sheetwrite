//! Columnar cell store for Sheetwrite, resident in WASM linear memory.
//!
//! Layout decisions:
//! - Values are stored **column-major** (each column is a contiguous run) so
//!   whole-column scans (sort/filter/aggregate) stay cache-local.
//! - A source cell is a tagged scalar: empty, number (`f64`), interned string,
//!   boolean, or formula. Strings are dictionary-encoded in a per-store pool;
//!   the cell payload holds the pool ID rather than a heap allocation.
//! - Styles are *not* held here as objects; the host owns the small style
//!   dictionary and the store keeps only a `u32` style id per cell. That keeps
//!   the large per-cell array in linear memory and the tiny dictionary in JS.
//! - Render-window reads cross the boundary in bulk (`get_window`) and return
//!   one packed fixed-width payload plus window-local formula-error strings.

#[cfg(not(feature = "formula-engine"))]
compile_error!(
    "SHEETWRITE_STORE_ONLY_BLOCKED: formula-entry-ast,dependency-index; \
     the store-only boundary must replace FormulaEntry::ast and FormulaGraph::index"
);

#[cfg(feature = "formula-engine")]
mod calc;
#[cfg(feature = "formula-engine")]
mod cell_move;
#[cfg(feature = "formula-engine")]
mod cells;
#[cfg(feature = "analysis")]
mod data_model;
#[cfg(feature = "formula-engine")]
mod derived;
#[cfg(feature = "formula-engine")]
mod eval;
#[cfg(feature = "analysis")]
mod families;
#[cfg(feature = "formula-engine")]
mod float_text;
#[cfg(feature = "formula-engine")]
mod formula_reads;
#[cfg(feature = "formula-engine")]
mod formula_rewrite;
#[cfg(feature = "formula-engine")]
mod formula_slots;
#[cfg(feature = "formula-engine")]
mod formula_tokens;
#[cfg(feature = "formula-engine")]
mod formula_xlsx;
#[cfg(feature = "formula-engine")]
mod graph;
#[cfg(feature = "formula-engine")]
mod memory;
#[cfg(feature = "formula-engine")]
mod permute;
#[cfg(feature = "analysis")]
mod pivot;
#[cfg(feature = "analysis")]
mod pivot_calc;
#[cfg(feature = "analysis")]
mod pivot_grouping;
#[cfg(feature = "analysis")]
mod pivot_show_as;
#[cfg(feature = "formula-engine")]
mod query;
#[cfg(feature = "formula-engine")]
mod row_order;
#[cfg(feature = "formula-engine")]
mod row_visibility;
#[cfg(feature = "formula-engine")]
mod sheet;
#[cfg(feature = "formula-engine")]
mod sort_text;
#[cfg(feature = "formula-engine")]
mod sorting;
#[cfg(feature = "formula-engine")]
mod spill;
#[cfg(feature = "formula-engine")]
mod store;
#[cfg(feature = "formula-engine")]
mod tables;
#[cfg(feature = "formula-engine")]
mod transfer;
#[cfg(feature = "formula-engine")]
mod types;
#[cfg(feature = "formula-engine")]
mod window;

#[cfg(all(test, feature = "formula-engine"))]
mod cell_move_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod cell_shift_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod external_reference_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod formula_rewrite_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod formula_syntax_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod formula_text_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod formula_tokens_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod local_paged_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod move_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod named_formula_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod number_search_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod permute_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod sort_order_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod structural_edit_tests;
#[cfg(all(test, feature = "formula-engine"))]
mod tests;

#[cfg(feature = "analysis")]
pub use families::{set_resident_families, take_pending_families};
#[cfg(feature = "formula-engine")]
pub use formula_tokens::{check_formula_syntax, formula_tokens, FormulaSyntaxError};
#[cfg(feature = "formula-engine")]
pub use formula_xlsx::{convert_xlsx_formulas, export_xlsx_formulas, xlsx_array_formulas};
#[cfg(feature = "formula-engine")]
pub use query::DistinctColumn;
#[cfg(feature = "analysis")]
pub use store::pivots::{PivotFields, PivotOutput};
#[cfg(feature = "formula-engine")]
pub use store::range_transfer::{RangeSnapshot, SourceSnapshot};
#[cfg(feature = "formula-engine")]
pub use store::{CellOut, CellSnapshot, CellStore};
#[cfg(feature = "formula-engine")]
pub use window::WindowView;

/// Names the engine accepts, including aliases.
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

#[cfg(all(test, feature = "formula-engine"))]
pub(crate) use sheet::*;
#[cfg(all(test, feature = "formula-engine"))]
pub(crate) use types::*;
