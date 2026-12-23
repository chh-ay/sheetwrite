//! The order in which a pass calculates its formulas: each after those it
//! reads. The walk keeps its own stack, because a chain of formulas can be as
//! long as a sheet.

use super::spill_edges::{EdgesBesideWritten, OnlyWritten};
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
/// circular reference in `results.circular`; with `keeps_results`, only those
/// without a result. Returns whether there is a circular reference.
pub(in crate::eval) fn order_formulas(
    inputs: OrderInputs<'_>,
    results: &mut FormulaResults,
    keeps_results: bool,
) -> bool {
    let index = inputs.index;
    if !index.has_formula_dependencies {
        return false;
    }

    with_group_marks(index, |ranges| {
        let mut walk = OrderWalk::new(inputs, ranges);
        walk.order = std::mem::take(&mut results.order);
        walk.order.clear();
        let mut found_cycle = false;
        // Column by column, so a column whose formulas read the cell above
        // never has more than one of them waiting.
        for node in 0..walk.formulas.len() {
            // A circular formula outside the pass starts finished.
            if walk.finish(node) != Outcome::Circular || walk.outside_pass(node) {
                continue;
            }

            found_cycle = true;
            let id = walk.formulas[node].1;
            if !keeps_results || !results.has(id) {
                results.circular.push(id);
            }
        }

        walk.order.append(&mut walk.reads_at_runtime);
        results.order = std::mem::take(&mut walk.order);
        results.ordered = true;
        found_cycle
    })
}

/// One wave of a pass with spills, in order.
pub(in crate::eval) struct WaveOrder {
    pub(in crate::eval) formulas: Vec<FormulaId>,
    /// Whether some formula comes before one it may read, because that one
    /// waits for it.
    pub(in crate::eval) skipped_an_edge: bool,
}

/// Lists the `spills` and the formulas of `wave` that they need, each after
/// those it may read. An edge that would close a circle is skipped: a spill
/// may turn out smaller than it could be, so this alone is no circular
/// reference.
pub(in crate::eval) fn order_wave(
    inputs: OrderInputs<'_>,
    wave: &FormulaWork,
    spills: impl Iterator<Item = FormulaId>,
    edges: SpillEdges<'_>,
) -> WaveOrder {
    with_group_marks(inputs.index, |ranges| {
        let located = |id: FormulaId| Some((inputs.slots.location(id)?, id));
        let formulas = WalkFormulas::new(wave.ids().filter_map(located).collect());
        let states = NodeStates::new(Progress::Waiting, formulas.len(), ranges);
        let mut walk = OrderWalk {
            slots: inputs.slots,
            index: inputs.index,
            formulas,
            states,
            paused: Vec::new(),
            order: Vec::new(),
            reads_at_runtime: Vec::new(),
            affected: None,
            beside_written: edges,
            skipped_an_edge: false,
        };
        for spill in spills {
            let cell = inputs.slots.location(spill);
            if let Some(node) = cell.and_then(|key| walk.formulas.node(key)) {
                walk.finish(node);
            }
        }

        walk.order.append(&mut walk.reads_at_runtime);
        WaveOrder {
            formulas: walk.order,
            skipped_an_edge: walk.skipped_an_edge,
        }
    })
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

struct Current<'a, Place> {
    edges: EdgeCursor<'a>,
    beside_written: Place,
    outcome: Outcome,
}

/// A node that waits for one it reads. Small, because a chain that runs up a
/// column keeps one for each row.
struct Paused<Place> {
    node: DependencyNode,
    next_edge: usize,
    beside_written: Place,
    outcome: Outcome,
}

struct OrderWalk<'a, Edges: EdgesBesideWritten> {
    slots: &'a FormulaStore,
    index: &'a DepIndex,
    formulas: WalkFormulas,
    states: NodeStates<'a, Progress>,
    paused: Vec<Paused<Edges::Place>>,
    order: Vec<FormulaId>,
    /// Formulas with [`Outcome::ReadsChosen`]. They run last, so that nearly
    /// every cell they choose is ready.
    reads_at_runtime: Vec<FormulaId>,
    /// The formulas of the pass, when circular formulas outside it joined.
    affected: Option<&'a FormulaWork>,
    beside_written: Edges,
    skipped_an_edge: bool,
}

impl<'a> OrderWalk<'a, OnlyWritten> {
    fn new(inputs: OrderInputs<'a>, ranges: &'a mut GroupMarks) -> Self {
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
            if affected.contains(id) {
                Progress::Waiting
            } else {
                Progress::Finished(Outcome::Circular)
            }
        };
        let (formulas, states, circular_pass) = if circular.is_empty() {
            let formulas = WalkFormulas::new(affected.ids().filter_map(located).collect());
            let states = NodeStates::new(Progress::Waiting, formulas.len(), ranges);
            (formulas, states, None)
        } else {
            // As in Excel, a formula that reads one that showed a circular
            // reference shows it too, also when this pass does not calculate
            // the one it reads.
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
            order: Vec::new(),
            reads_at_runtime: Vec::new(),
            affected: circular_pass,
            beside_written: OnlyWritten,
            skipped_an_edge: false,
        }
    }
}

impl<'a, Edges: EdgesBesideWritten> OrderWalk<'a, Edges> {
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
                    beside_written: waiting.beside_written,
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
                beside_written: paused.beside_written,
                outcome: paused.outcome.max(outcome),
            };
        }
    }

    fn start(&mut self, node: DependencyNode) -> Current<'a, Edges::Place> {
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
            beside_written: Edges::Place::default(),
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
    fn next_unfinished(
        &mut self,
        current: &mut Current<'_, Edges::Place>,
    ) -> Option<DependencyNode> {
        while current.outcome != Outcome::Circular {
            let written = current
                .edges
                .next_dependency(self.slots, self.index, &self.formulas);
            let dependency = match written {
                Some(dependency) => dependency,
                None => self.beside_written.next(
                    &mut current.beside_written,
                    &current.edges,
                    self.slots,
                    &self.formulas,
                )?,
            };

            match self.states.get(dependency) {
                Some(Progress::Finished(outcome)) => {
                    current.outcome = current.outcome.max(outcome);
                }
                Some(Progress::Started) if Edges::SKIPS_CIRCLES => {
                    self.skipped_an_edge = true;
                }
                Some(Progress::Started) => current.outcome = Outcome::Circular,
                Some(Progress::Waiting) | None => return Some(dependency),
            }
        }
        None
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
