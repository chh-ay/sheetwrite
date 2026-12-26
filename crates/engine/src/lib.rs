//! Cells, formulas and calculation, and the workbook that joins them. A caller outside uses the
//! public modules; the others lie behind them.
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

/// Functions that an app adds.
pub mod custom_function;
/// CSV and Excel files into sheets, and back.
pub mod files;
/// Help while somebody types a formula: its parts, its errors, the names of functions.
pub mod formula_help;
/// What the program around the engine gives it: the time, and code that loads later.
pub mod host;
/// An open workbook: edit, check, undo, and questions about it.
pub mod workbook;

/// What a formula gives, and in which order formulas run.
mod calculate;
/// The data model: relationships, measures, and their language, DAX.
mod data_model;
/// Find, sort, filter, distinct values, and the jumps of Ctrl+Arrow.
mod find_and_sort;
/// The text of formulas: reading, writing, moving references, Excel's spelling in files.
mod formula;
/// Numbers and dates as text, and typed text as values.
mod number_text;
/// Pivot tables: groups, totals and layout.
mod pivot;
/// Regular expressions that always end.
mod regular_expression;
/// The cells of one sheet, how they are stored, and which of them an array fills.
mod sheet;
/// The sheets of a workbook, and every change that is made to them.
mod store;
/// The value of a cell or a formula. Everything above uses it.
mod value;
/// What somebody sees in a part of a sheet.
mod view;

// Both go with the old calls.
mod formula_reads;
mod transfer;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;

use sheetwrite_base::number::number_conversion as convert;

// The old calls hand these out. Each goes with its call, once that is an edit or a question of
// `Workbook`.
pub use calculate::SpillHolderChange;
pub use data_model::dax::check_dax_syntax;
pub use data_model::dax::rename_dax_reference;
pub use find_and_sort::distinct::DistinctColumn;
pub use find_and_sort::find::FindSession;
pub use find_and_sort::sort_keys::text_ranks;
pub use formula::excel_spelling::convert_xlsx_formulas;
pub use formula::excel_spelling::export_xlsx_formulas;
pub use formula::excel_spelling::formula_for_file;
pub use formula::excel_spelling::typed_formula;
pub use formula::excel_spelling::xlsx_array_formulas;
pub use formula::excel_spelling::SeveralValues;
pub use formula::formula_rewrite::formula_after_edit;
pub use formula::formula_rewrite::line_edits;
pub use formula::formula_rewrite::range_after_cell_move;
pub use formula::formula_rewrite::remove_formula_sheet;
pub use formula::formula_rewrite::rename_formula_sheet;
pub use formula::formula_rewrite::rename_structured_reference;
pub use formula::formula_rewrite::translate_formula;
pub use sheet::sheet_handle::SheetHandle;
pub use sheetwrite_document::edit::MadeBy;
pub use store::lost_formulas::LostFormulas;
pub use store::lost_formulas::MoveLosses;
pub use store::names::NameInput;
pub use store::names::NameRefusal;
pub use store::names::NameTarget;
pub use store::names::RefusedName;
pub use store::objects::object_changes_after_edit;
pub use store::pivots::PivotFields;
pub use store::pivots::PivotOutput;
pub use store::planned_unsaved_cells::PlannedRoom;
pub use store::range_transfer::RangeSnapshot;
pub use store::range_transfer::SourceSnapshot;
pub use store::CellOut;
pub use store::CellSnapshot;
pub use store::CellStore;
pub use transfer::TransferSource;
pub use value::types::AbsCellKey;
pub use value::types::CellKey;
pub use value::types::Value;
pub use view::shown_numbers::NumberFormat;
pub use view::shown_numbers::NumberFormatter;
pub use view::window::WindowView;

#[must_use]
pub fn function_names() -> Vec<String> {
    formula::function_names()
}

#[cfg(test)]
pub(crate) use sheet::*;
#[cfg(test)]
pub(crate) use value::types::*;
