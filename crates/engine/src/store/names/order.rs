//! The order in which name formulas are worked out: each after the names it
//! uses. The walk keeps its own stack, because names can use one another in a
//! chain of any length.

use super::uses::walk;
use super::{DefinedName, NameEntry, NameTable};
use crate::calc::Ast;

/// Where a formula is in the table: its entry, and its place among the
/// entry's definitions.
pub(super) type FormulaPosition = (usize, usize);

enum Step {
    Enter(usize),
    Leave(usize),
}

/// Every name formula of `table`, each after the formulas of the names it
/// uses. Names that use each other come in any order.
pub(super) fn bottom_up(table: &NameTable) -> Vec<FormulaPosition> {
    let entries = table.entries();
    let mut entered = vec![false; entries.len()];
    let mut order = Vec::new();
    let mut steps = Vec::new();
    for root in 0..entries.len() {
        steps.push(Step::Enter(root));
        while let Some(step) = steps.pop() {
            match step {
                Step::Leave(index) => order.extend(formulas_at(entries, index)),
                // A name that a formula used first has no entry yet.
                Step::Enter(index) if entered.get(index) == Some(&false) => {
                    entered[index] = true;
                    steps.push(Step::Leave(index));
                    enter_used_names(entries, index, &mut steps);
                }
                Step::Enter(_) => {}
            }
        }
    }
    order
}

fn formulas_at(entries: &[NameEntry], index: usize) -> impl Iterator<Item = FormulaPosition> + '_ {
    let definitions = entries[index].definitions.iter().enumerate();
    definitions.filter_map(move |(place, (_, definition))| {
        matches!(definition, DefinedName::Formula(_)).then_some((index, place))
    })
}

fn enter_used_names(entries: &[NameEntry], index: usize, steps: &mut Vec<Step>) {
    let entry = &entries[index];
    if let Some(qualified) = entry.qualified() {
        steps.push(Step::Enter(qualified.name.index()));
    }
    for (_, definition) in &entry.definitions {
        let DefinedName::Formula(formula) = definition else {
            continue;
        };
        walk(&formula.expression, &mut |node| {
            if let Ast::DefinedName(id, _) = node {
                steps.push(Step::Enter(id.index()));
            }
        });
    }
}
