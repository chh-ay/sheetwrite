//! Edits as a person or a program asks for them. Each list is planned first,
//! which changes nothing, and then applied as a whole or not at all.

pub(crate) mod apply;
pub(crate) mod cell_input;
mod changed_cells;
mod closed_cells;
pub(crate) mod edit;
mod formula_inputs;
mod open_cells;
mod plan;
pub(crate) mod problems;
pub(crate) mod refused_cells;
pub(crate) mod result;
mod target;
mod validation;
mod value_problems;
mod whole_rows;
pub(crate) mod workbook;
