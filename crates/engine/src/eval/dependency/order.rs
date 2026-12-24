//! The order in which a pass calculates its formulas: each after those it
//! reads. The walk keeps its own stack, because a chain of formulas can be as
//! long as a sheet.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::eval) struct OrderInputs<'a> {
    pub(in crate::eval) sheets: &'a [SheetData],
    pub(in crate::eval) slots: &'a FormulaStore,
    /// The formulas of the pass.
    pub(in crate::eval) affected: &'a FormulaWork,
    pub(in crate::eval) index: &'a DepIndex,
    /// The formulas that showed a circular reference after an earlier pass.
    pub(in crate::eval) circular: &'a FormulaBits,
}

/// Lists the formulas of the pass in `results.order`, and those on or behind a
/// circular reference in `results.circular`, unless they have a result.
pub(in crate::eval) fn order_formulas(inputs: OrderInputs<'_>, results: &mut FormulaResults) {
    results.circular.clear();
    let index = inputs.index;
    if !index.has_formula_dependencies {
        return;
    }

    with_group_marks(index, |ranges| {
        let mut walk = OrderWalk::new(inputs, results, ranges);
        walk.order = std::mem::take(&mut results.order);
        walk.order.clear();
        // Column by column, so a column whose formulas read the cell above
        // never has more than one of them waiting.
        for node in 0..walk.formulas.len() {
            // A circular formula outside the pass starts finished.
            if walk.finish(node) != Outcome::Circular || walk.outside_pass(node) {
                continue;
            }

            let id = walk.formulas[node].1;
            if !results.has(id) {
                results.circular.push(id);
            }
        }

        walk.order.append(&mut walk.reads_at_runtime);
        results.order = std::mem::take(&mut walk.order);
        results.ordered = true;
    });
}

#[derive(Clone, Copy)]
enum Progress {
    Waiting,
    /// Not finished: reaching it again closes a cycle.
    Started,
    Finished(Outcome),
}

/// Sorted: a formula is as bad as the worst it reads.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Outcome {
    ReadsKnown,
    /// OFFSET or INDIRECT choose cells while it runs, or while a formula it
    /// reads runs.
    ReadsChosen,
    Circular,
}

struct Current<'a> {
    edges: EdgeCursor<'a>,
    outcome: Outcome,
}

/// A node that waits for one it reads. Small, because a chain that runs up a
/// column keeps one for each row.
struct Paused {
    node: DependencyNode,
    next_edge: usize,
    outcome: Outcome,
}

struct OrderWalk<'a> {
    slots: &'a FormulaStore,
    index: &'a DepIndex,
    formulas: WalkFormulas,
    states: NodeStates<'a, Progress>,
    paused: Vec<Paused>,
    /// Formulas with [`Outcome::ReadsKnown`] that a range has met: they change
    /// nothing for the next one.
    passed: Passed,
    order: Vec<FormulaId>,
    /// Formulas with [`Outcome::ReadsChosen`]. They run last, so that nearly
    /// every cell they choose is ready.
    reads_at_runtime: Vec<FormulaId>,
    /// The formulas of the pass, when circular formulas outside it joined.
    affected: Option<&'a FormulaWork>,
}

impl<'a> OrderWalk<'a> {
    fn new(inputs: OrderInputs<'a>, results: &FormulaResults, ranges: &'a mut GroupMarks) -> Self {
        let OrderInputs {
            sheets,
            slots,
            affected,
            index,
            circular,
        } = inputs;
        let located = |id: FormulaId| {
            slots.get(id)?;
            let key = slots.location(id)?;
            debug_assert_eq!(
                sheets
                    .get(key.sheet.index())
                    .and_then(|sheet| sheet.formulas.id(key.local())),
                Some(id),
                "an occupied formula slot is indexed at its location"
            );
            Some((key, id))
        };
        let start = |&(_, id): &(AbsCellKey, FormulaId)| {
            let is_known = !affected.contains(id) || results.has(id);
            if is_known && circular.contains(id) {
                Progress::Finished(Outcome::Circular)
            } else {
                Progress::Waiting
            }
        };
        let (formulas, states, circular_pass) = if circular.is_empty() {
            let formulas = WalkFormulas::new(affected.ids().filter_map(located).collect());
            let states = NodeStates::new(Progress::Waiting, formulas.len(), ranges);
            (formulas, states, None)
        } else {
            // As in Excel, a formula that reads one that showed a circular
            // reference shows it too, also when this pass does not calculate
            // the one it reads, or has already.
            let outside = circular.ids().filter(|&id| !affected.contains(id));
            let formulas =
                WalkFormulas::new(affected.ids().chain(outside).filter_map(located).collect());
            let states = NodeStates::from_formulas(formulas.0.iter().map(start).collect(), ranges);
            (formulas, states, Some(affected))
        };
        Self {
            slots,
            index,
            formulas,
            states,
            paused: Vec::new(),
            passed: Passed::default(),
            order: Vec::new(),
            reads_at_runtime: Vec::new(),
            affected: circular_pass,
        }
    }

    fn outside_pass(&self, node: usize) -> bool {
        self.affected
            .is_some_and(|affected| !affected.contains(self.formulas[node].1))
    }

    /// Finishes formula `root` after everything it reads.
    fn finish(&mut self, root: usize) -> Outcome {
        let root_node = DependencyNode::Formula(root);
        if let Some(Progress::Finished(outcome)) = self.states.get(root_node) {
            return outcome;
        }

        let mut current = self.start(root_node);
        loop {
            if let Some(dependency) = self.next_unfinished(&mut current) {
                let started = self.start(dependency);
                let waiting = std::mem::replace(&mut current, started);
                self.paused.push(Paused {
                    node: waiting.edges.node,
                    next_edge: waiting.edges.next,
                    outcome: waiting.outcome,
                });
                continue;
            }

            let outcome = current.outcome;
            self.set_finished(current.edges.node, outcome);
            let Some(paused) = self.paused.pop() else {
                return outcome;
            };
            current = Current {
                edges: EdgeCursor::at(
                    self.slots,
                    self.index,
                    &self.formulas,
                    paused.node,
                    paused.next_edge,
                ),
                outcome: paused.outcome.max(outcome),
            };
        }
    }

    fn start(&mut self, node: DependencyNode) -> Current<'a> {
        self.states.set(node, Progress::Started);
        let reads_chosen = match node {
            DependencyNode::Formula(position) => self
                .slots
                .get(self.formulas[position].1)
                .is_some_and(FormulaEntry::reads_at_runtime),
            DependencyNode::Range(_) => false,
        };
        Current {
            edges: EdgeCursor::new(self.slots, self.index, &self.formulas, node),
            outcome: if reads_chosen {
                Outcome::ReadsChosen
            } else {
                Outcome::ReadsKnown
            },
        }
    }

    /// The next node that `current` reads and that is not finished; `None`
    /// also once `current` is known to be circular.
    #[inline]
    fn next_unfinished(&mut self, current: &mut Current<'_>) -> Option<DependencyNode> {
        while current.outcome != Outcome::Circular {
            let dependency = current.edges.next_dependency(
                self.slots,
                self.index,
                &self.formulas,
                &mut self.passed,
            )?;
            match self.states.get(dependency) {
                Some(Progress::Finished(outcome)) => self.meet(current, dependency, outcome),
                Some(Progress::Started) => current.outcome = Outcome::Circular,
                Some(Progress::Waiting) | None => return Some(dependency),
            }
        }
        None
    }

    /// Takes over the outcome of `dependency`, which is finished.
    #[inline]
    fn meet(&mut self, current: &mut Current<'_>, dependency: DependencyNode, outcome: Outcome) {
        if outcome == Outcome::ReadsKnown {
            current
                .edges
                .pass(dependency, &self.formulas, &mut self.passed);
        }
        current.outcome = current.outcome.max(outcome);
    }

    fn set_finished(&mut self, node: DependencyNode, outcome: Outcome) {
        self.states.set(node, Progress::Finished(outcome));
        let DependencyNode::Formula(position) = node else {
            return;
        };
        let id = self.formulas[position].1;
        match outcome {
            Outcome::ReadsKnown => self.order.push(id),
            Outcome::ReadsChosen => self.reads_at_runtime.push(id),
            Outcome::Circular => {}
        }
    }
}
