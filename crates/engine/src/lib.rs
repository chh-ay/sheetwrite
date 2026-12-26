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
#![cfg_attr(
    target_arch = "wasm32",
    allow(
        dead_code,
        unused_imports,
        reason = "`files::xlsx` isn't in this build yet; the native lint still finds dead code"
    )
)]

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
mod cell_area;
mod cell_move;
mod cells;
mod clock;
mod data_model;
mod dax;
mod derived;
mod eval;
mod families;
pub mod files;
mod float_text;
mod formula_reads;
mod formula_rewrite;
mod formula_slots;
mod formula_tokens;
mod formula_xlsx;
mod graph;
mod permute;
mod pivot;
mod query;
mod regular_expression;
mod row_order;
mod row_visibility;
mod sheet;
mod sheet_handle;
mod shown_numbers;
mod slab_id;
mod sorting;
mod spill;
mod stack;
mod store;
mod tables;
mod transfer;
mod types;
mod window;
mod workbook;

#[cfg(test)]
mod cell_move_tests;
#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod formula_rewrite_tests;
#[cfg(test)]
mod formula_tokens_tests;
#[cfg(test)]
mod number_keys_tests;
#[cfg(test)]
mod permute_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;

use sheetwrite_base::number_conversion as convert;

pub use clock::ChosenClock;
pub use clock::Clock;
pub use clock::ClockConflict;
pub use data_model::KeyProblem;
pub use dax::check_dax_syntax;
pub use dax::rename_dax_reference;
pub use eval::custom::CustomArgument;
pub use eval::custom::CustomCallOrigin;
pub use eval::custom::CustomFunction;
pub use eval::custom::CustomImplementation;
pub use eval::needed_code::request_code_of;
pub use eval::SpillHolderChange;
pub use families::{set_resident_families, take_pending_families};
pub use formula_rewrite::formula_after_edit;
pub use formula_rewrite::line_edits;
pub use formula_rewrite::range_after_cell_move;
pub use formula_rewrite::remove_formula_sheet;
pub use formula_rewrite::rename_formula_sheet;
pub use formula_rewrite::rename_structured_reference;
pub use formula_rewrite::translate_formula;
pub use formula_tokens::{check_formula_syntax, formula_tokens, local_names, FormulaSyntaxError};
pub use formula_xlsx::{convert_xlsx_formulas, export_xlsx_formulas, xlsx_array_formulas};
pub use pivot::{PivotChartData, PivotChartItem, PivotColumnKind, PivotSeries};
pub use query::distinct::DistinctColumn;
pub use query::find::FindSession;
pub use query::sort_keys::text_ranks;
pub use sheet_handle::SheetHandle;
pub use sheetwrite_document::MadeBy;
pub use shown_numbers::NumberFormat;
pub use shown_numbers::NumberFormatter;
pub use stack::set_family_stack;
pub use store::edits::undo_record::RecordedUndo;
pub use store::lost_formulas::LostFormulas;
pub use store::lost_formulas::MoveLosses;
pub use store::names::NameInput;
pub use store::names::NameRefusal;
pub use store::names::NameTarget;
pub use store::names::RefusedName;
pub use store::objects::object_changes_after_edit;
pub use store::pivots::{
    DashboardChoice, PivotButton, PivotCell, PivotCellItem, PivotCellPart, PivotCells, PivotFields,
    PivotFormats, PivotInView, PivotMemory, PivotOutput, PivotRowDepth, PivotSourceColumn,
    ShownDashboardItem, SlicerItem, VisibleCells,
};
pub use store::planned_unsaved_cells::PlannedRoom;
pub use store::range_transfer::{RangeSnapshot, SourceSnapshot};
pub use store::relationships::RelationshipError;
pub use store::stored_tables::StoredColumn;
pub use store::stored_tables::StoredTable;
pub use store::{CellOut, CellSnapshot, CellStore};
pub use transfer::TransferSource;
pub use types::AbsCellKey;
pub use types::CellKey;
pub use types::Value;
pub use window::WindowView;
pub use workbook::Workbook;

#[must_use]
pub fn function_names() -> Vec<String> {
    calc::function_names()
}

#[cfg(test)]
pub(crate) use sheet::*;
#[cfg(test)]
pub(crate) use types::*;
