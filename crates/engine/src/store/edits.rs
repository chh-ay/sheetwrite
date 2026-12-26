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
mod paste_operations;
pub(super) mod room;
pub(crate) mod rule_formulas;
pub(super) mod sheet_changes;
mod sort_order;
mod spill_marks;
mod structural_changes;
mod tried_values;
mod typing;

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
