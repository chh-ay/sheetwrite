//! What the plan of a list of edits asks of the cells and formulas of the
//! workbook.

mod held_cells;
mod made_changes;
pub(crate) mod rule_formulas;
mod tried_values;
pub(crate) mod workbook_view;

#[cfg(test)]
mod tests;
