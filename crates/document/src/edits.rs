//! Edits as a person or a program asks for them. Each list is planned first,
//! which changes nothing, and then applied as a whole or not at all.

pub(crate) mod allowed_change;
pub(crate) mod apply;
pub(crate) mod cell_input;
mod closed_cells;
pub(crate) mod edit;
pub(crate) mod link_plan;
mod merge_plan;
mod object_plan;
mod open_cells;
mod plan;
mod problems;
pub(crate) mod result;
mod settings_plan;
mod sheet_plan;
mod target;
mod validation;
mod value_problems;
pub(crate) mod whole_rows;
pub(crate) mod workbook;
