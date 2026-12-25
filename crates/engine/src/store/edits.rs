//! What the plan of a list of edits asks of the cells and formulas of the
//! workbook.

mod carried_along;
mod cells_before;
mod cells_to_send;
pub(crate) mod changes_in_steps;
mod held_cells;
mod linked_sheets;
#[cfg(test)]
mod linked_tests;
pub(crate) mod made_changes;
pub(crate) mod open_workbook;
pub(super) mod room;
pub(crate) mod rule_formulas;
pub(super) mod sheet_changes;
mod sort_order;
mod spill_marks;
mod structural_changes;
mod tried_values;
mod typing;
pub(crate) mod undo_record;

#[cfg(test)]
mod confirmed_changes;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod sheet_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod whole_store;
