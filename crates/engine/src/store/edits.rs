//! What the plan of a list of edits asks of the cells and formulas of the
//! workbook.

mod carried_along;
mod cells_before;
pub(crate) mod changes_in_steps;
mod copied_cells;
mod fill_series;
mod held_cells;
pub(crate) mod made_changes;
pub(crate) mod open_workbook;
pub(super) mod room;
pub(crate) mod rule_formulas;
mod sort_order;
mod spill_marks;
mod structural_changes;
mod tried_values;
mod typing;

pub(crate) mod cell_area;
pub(crate) mod cell_move;
#[cfg(test)]
mod cell_move_tests;
#[cfg(test)]
mod confirmed_changes;
pub(crate) mod permute;
#[cfg(test)]
mod permute_tests;
pub(crate) mod row_order;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod whole_store;
