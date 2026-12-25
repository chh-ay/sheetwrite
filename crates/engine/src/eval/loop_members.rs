//! Which formulas are in a loop: those that lead to each other through what they
//! really read.
//!
//! What a loop shows depends on all its members, so they are found together. Each
//! runs once while none of them has a result, and reads the others as at the start
//! of the loop, see [`LoopStart`]. What it reads after that counts. So the members
//! follow from the sheet, not from the order of typing.

use rustc_hash::FxHashSet;

use super::recompute::spill_cells;
use super::reference::RuntimeReads;
use super::unfinished::LoopStart;
use super::EvalPass;
use crate::formula_slots::{FormulaId, FormulaMap, FormulaResults, FormulaWork};
use crate::store::CellStore;

/// Formulas without a result, and which of them each one reads.
pub(super) struct OpenReads {
    formulas: Vec<FormulaId>,
    reads: Vec<Vec<usize>>,
}

impl OpenReads {
    pub(super) fn loops(&self) -> Vec<Vec<FormulaId>> {
        circles(&self.reads)
            .into_iter()
            .map(|places| places.into_iter().map(|at| self.formulas[at]).collect())
            .collect()
    }

    /// What `members` read that isn't one of them.
    pub(super) fn beside<'a>(
        &'a self,
        members: &'a FormulaWork,
    ) -> impl Iterator<Item = FormulaId> + 'a {
        let own = self.formulas.iter().zip(&self.reads);
        own.filter(|&(&id, _)| members.contains(id))
            .flat_map(|(_, reads)| reads.iter().map(|&at| self.formulas[at]))
            .filter(|&id| !members.contains(id))
    }
}

impl CellStore {
    /// The loops that `formulas` form with each other, outside a pass.
    pub(super) fn loops_among(&self, formulas: &FormulaWork) -> Vec<Vec<FormulaId>> {
        let mut results = FormulaResults::default();
        results.spill_pass().spills = self.spills_of(formulas);
        let roots: Vec<FormulaId> = formulas.ids().collect();
        let draws = self.random.replace_state(0);
        let reads = self.open_reads(&roots, LoopStart::Empty, formulas, &mut results);
        let mut loops = reads.loops();
        self.random.replace_state(draws);

        // A spill over cells that it reads was refused, so no run meets them.
        let in_loop: FxHashSet<FormulaId> = loops.iter().flatten().copied().collect();
        let refused = roots
            .into_iter()
            .filter(|&id| !in_loop.contains(&id) && self.wants_cells_it_reads(id));
        loops.extend(refused.map(|id| vec![id]));
        loops
    }

    fn wants_cells_it_reads(&self, id: FormulaId) -> bool {
        let cell = self.formula_slots.location(id);
        let wanted = cell.and_then(|key| {
            let range = self.sheets[key.sheet].spill.attempt(key.local())?;
            Some(spill_cells(key.sheet, range))
        });
        wanted.is_some_and(|area| self.reads_written(id, area))
    }

    /// What `roots` lead to by what they read, among the formulas of the pass
    /// without a result.
    pub(super) fn open_reads(
        &self,
        roots: &[FormulaId],
        start: LoopStart,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> OpenReads {
        let mut met: Vec<FormulaId> = Vec::new();
        let mut places = FormulaMap::default();
        let mut place_of = |id: FormulaId, met: &mut Vec<FormulaId>| {
            let place = *places.get_or_insert(id, met.len());
            if place == met.len() {
                met.push(id);
            }
            place
        };
        for &id in roots {
            place_of(id, &mut met);
        }

        let mut reads = Vec::new();
        while let Some(&id) = met.get(reads.len()) {
            let mut places_read = Vec::new();
            for read in self
                .reads_without_result(id, start, affected, results)
                .ids()
            {
                places_read.push(place_of(read, &mut met));
            }
            reads.push(places_read);
        }

        OpenReads {
            formulas: met,
            reads,
        }
    }

    /// The formulas without a result that `id` reads. The run leaves nothing behind:
    /// it asks the host nothing, and what OFFSET and INDIRECT chose is put back.
    fn reads_without_result(
        &self,
        id: FormulaId,
        start: LoopStart,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> FormulaWork {
        let chosen = results.spill_pass().chosen.get(id).cloned();
        let running = std::mem::take(&mut results.unfinished);
        results.unfinished.start_search(start);

        let spill = self.pending_anchor(id, results);
        let mut pass = EvalPass { affected, results };
        // Only what it read counts, whatever it gives.
        if let Some(anchor) = spill {
            let _matrix = self.eval_anchor_formula(anchor, &mut pass);
        } else {
            let _value = self.eval_formula_body(id, &mut pass);
        }

        let mut search = std::mem::replace(&mut results.unfinished, running);
        let entry = results
            .spill_pass()
            .chosen
            .get_or_insert(id, RuntimeReads::default());
        *entry = chosen.unwrap_or_default();
        search.take_missing()
    }
}

/// The circles in a graph, given by the nodes that each node reads: its strongly
/// connected components, by Tarjan's algorithm, without the nodes in no circle.
fn circles(reads: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let mut search = CircleSearch {
        reads,
        order: vec![NOT_MET; reads.len()],
        lowest: vec![NOT_MET; reads.len()],
        is_closed: vec![false; reads.len()],
        open: Vec::new(),
        count: 0,
        found: Vec::new(),
    };
    for root in 0..reads.len() {
        if search.order[root] == NOT_MET {
            search.walk_from(root);
        }
    }
    search.found
}

const NOT_MET: usize = usize::MAX;

struct CircleSearch<'a> {
    reads: &'a [Vec<usize>],
    /// When each node was met.
    order: Vec<usize>,
    /// The earliest open node that each one leads to.
    lowest: Vec<usize>,
    is_closed: Vec<bool>,
    /// Met, but their circle isn't complete yet.
    open: Vec<usize>,
    count: usize,
    found: Vec<Vec<usize>>,
}

impl CircleSearch<'_> {
    fn walk_from(&mut self, root: usize) {
        self.meet(root);
        // Each node with the place of the read that comes next.
        let mut path = vec![(root, 0)];
        while let Some((node, next)) = path.pop() {
            if let Some(&read) = self.reads[node].get(next) {
                path.push((node, next + 1));
                self.follow(node, read, &mut path);
                continue;
            }
            self.leave(node);
            if let Some(&(reader, _)) = path.last() {
                self.lowest[reader] = self.lowest[reader].min(self.lowest[node]);
            }
        }
    }

    fn follow(&mut self, node: usize, read: usize, path: &mut Vec<(usize, usize)>) {
        if self.order[read] == NOT_MET {
            self.meet(read);
            path.push((read, 0));
            return;
        }
        if !self.is_closed[read] {
            self.lowest[node] = self.lowest[node].min(self.order[read]);
        }
    }

    fn meet(&mut self, node: usize) {
        self.order[node] = self.count;
        self.lowest[node] = self.count;
        self.count += 1;
        self.open.push(node);
    }

    /// Closes the circle of `node` when it was the first one met of it.
    fn leave(&mut self, node: usize) {
        if self.lowest[node] != self.order[node] {
            return;
        }
        let first = self.open.iter().rposition(|&other| other == node);
        let members = self.open.split_off(first.unwrap_or(0));
        for &member in &members {
            self.is_closed[member] = true;
        }
        if members.len() > 1 || self.reads[node].contains(&node) {
            self.found.push(members);
        }
    }
}
