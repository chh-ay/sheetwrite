//! Every JavaScript export of the engine: names, parameter descriptions, docs
//! and conversions. An export only converts and calls `sheetwrite_engine`; what
//! it does is decided there. The published type declarations come from here.
#![cfg(target_arch = "wasm32")]
#![expect(
    clippy::too_many_arguments,
    reason = "JavaScript passes plain numbers and typed arrays, without building an object for each call"
)]

pub mod calculation;
pub mod cell_store;
pub mod cells;
pub mod csv;
pub mod data_model;
pub mod data_model_save;
pub mod edits_and_loading;
pub mod formula_text;
mod host_functions;
mod javascript;
pub mod loaded_modules;
pub mod memory_steps;
pub mod moving_cells;
pub mod names_and_tables;
pub mod number_formats;
pub mod objects;
pub mod opening;
pub mod panics;
pub mod pivots;
pub mod range_snapshots;
pub mod searching_and_sorting;
pub mod sheets;
pub mod styles;
pub mod undo_steps;
pub mod view;
pub mod window;
pub mod workbook;
pub mod xlsx;
pub mod xlsx_export;
