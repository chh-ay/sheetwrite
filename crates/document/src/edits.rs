//! Edits as a person or a program asks for them. Each list is planned first,
//! which changes nothing, and then applied as a whole or not at all.

pub(crate) mod apply;
pub(crate) mod apply_undo;
pub(crate) mod cell_input;
pub(crate) mod cell_styles;
mod copied_objects;
pub(crate) mod copied_parts;
pub(crate) mod edit;
pub(crate) mod locks;
mod open_cells;
pub(crate) mod plan;
pub(crate) mod problems;
pub(crate) mod received_block;
pub(crate) mod result;
mod target;
#[cfg(test)]
mod typescript_tests;
mod validation;
mod value_problems;
pub(crate) mod workbook;
