//! Edits as a person or a program asks for them. Each list is planned first,
//! which changes nothing, and then applied as a whole or not at all.

pub(crate) mod allowed_change;
pub(crate) mod apply;
pub(crate) mod apply_undo;
pub(crate) mod cell_input;
pub(crate) mod cell_styles;
mod closed_cells;
mod copied_objects;
pub(crate) mod copied_parts;
pub(crate) mod edit;
mod merge_plan;
mod merged_cells;
mod new_table_plan;
mod object_plan;
mod open_cells;
pub(crate) mod plan;
pub(crate) mod problems;
pub(crate) mod result;
mod table_plan;
mod table_rows_plan;
mod taken_cells;
mod target;
mod validation;
mod value_problems;
pub(crate) mod workbook;
