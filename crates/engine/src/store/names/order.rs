//! The order in which name formulas are worked out: each after the names it
//! uses. The walk keeps its own stack, because names can use one another in a
//! chain of any length.

use rustc_hash::FxHashSet;

use super::uses::walk;
use super::{NameEntry, NameTable};
use crate::calc::{Ast, NameId};

/// Where a formula is in the table: its entry, and its place among the
/// entry's definitions.
pub(super) type FormulaPosition = (usize, usize);

enum Step {
    Enter(NameId),
    Leave(NameId),
}

/// The formulas of `names`, each after those of the names it uses. Names that
/// use each other come in the order of the table.
pub(super) fn bottom_up(table: &NameTable, names: &FxHashSet<NameId>) -> Vec<FormulaPosition> {
    let entries = table.entries();
    let mut waiting = names.clone();
    let mut roots: Vec<NameId> = names.iter().copied().collect();
    roots.sort_unstable();

    let mut order = Vec::new();
    let mut steps = Vec::new();
    for root in roots {
        steps.push(Step::Enter(root));
        while let Some(step) = steps.pop() {
            match step {
                Step::Leave(id) => {
                    let formulas = entries[id.index()].formulas();
                    order.extend(formulas.map(|(place, ..)| (id.index(), place)));
                }
                Step::Enter(id) if waiting.remove(&id) => {
                    steps.push(Step::Leave(id));
                    enter_used_names(&entries[id.index()], &mut steps);
                }
                Step::Enter(_) => {}
            }
        }
    }
    order
}

fn enter_used_names(entry: &NameEntry, steps: &mut Vec<Step>) {
    if let Some(qualified) = entry.qualified() {
        steps.push(Step::Enter(qualified.name));
    }
    for (_, _, formula) in entry.formulas() {
        walk(&formula.expression, &mut |node| {
            if let Ast::DefinedName(id, _) = node {
                steps.push(Step::Enter(*id));
            }
        });
    }
}
