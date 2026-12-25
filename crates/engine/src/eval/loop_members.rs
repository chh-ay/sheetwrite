//! Which formulas are in a loop: those that lead to each other through what they
//! really read.
//!
//! What a loop shows depends on all its members, so they are found together. Each
//! runs once while none of them has a result, and reads the others as at the start
//! of the loop, see [`LoopStart`]. What it reads after that counts. So the members
//! follow from the sheet, not from the order of typing.

use rustc_hash::FxHashSet;

use super::matrix::EvalMatrix;
use super::recompute::{spill_cells, PendingAnchor};
use super::reference::RuntimeReads;
use super::unfinished::LoopStart;
use super::EvalPass;
use crate::formula_slots::{FormulaId, FormulaMap, FormulaResults, FormulaWork};
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::CellRange;

/// Formulas without a result, and which of them each one reads.
pub(super) struct OpenReads {
    formulas: Vec<FormulaId>,
    reads: Vec<Vec<usize>>,
}

impl OpenReads {
    /// What `roots` lead to, where `run` gives the formulas without a result that one
    /// reads.
    pub(super) fn from_roots(
        roots: &[FormulaId],
        mut run: impl FnMut(FormulaId) -> FormulaWork,
    ) -> Self {
        let mut met = FormulaWork::default();
        let mut places = FormulaMap::default();
        for &id in roots {
            if met.insert(id) {
                places.get_or_insert(id, met.len() - 1);
            }
        }

        let mut reads = Vec::new();
        while let Some(id) = met.id_at(reads.len()) {
            let mut places_read = Vec::new();
            for read in run(id).ids() {
                met.insert(read);
                places_read.push(*places.get_or_insert(read, met.len() - 1));
            }
            reads.push(places_read);
        }
        Self {
            formulas: met.ids().collect(),
            reads,
        }
    }

    pub(super) fn loops(&self) -> Vec<Vec<FormulaId>> {
        circles(&self.reads)
            .into_iter()
            .map(|places| places.into_iter().map(|at| self.formulas[at]).collect())
            .collect()
    }

    /// Those of `resting` that lead to none of `chain`.
    pub(super) fn apart_from(&self, chain: &[FormulaId], resting: &FormulaWork) -> FormulaWork {
        let mut readers = vec![Vec::new(); self.formulas.len()];
        for (reader, reads) in self.reads.iter().enumerate() {
            for &read in reads {
                readers[read].push(reader);
            }
        }

        let is_in_chain = |&at: &usize| chain.contains(&self.formulas[at]);
        let mut found: Vec<usize> = (0..self.formulas.len()).filter(is_in_chain).collect();
        let mut leads_there = FormulaWork::default();
        while let Some(at) = found.pop() {
            for &reader in &readers[at] {
                if leads_there.insert(self.formulas[reader]) {
                    found.push(reader);
                }
            }
        }
        let mut apart = FormulaWork::default();
        apart.extend(resting.ids().filter(|&id| !leads_there.contains(id)));
        apart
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
        let reads = OpenReads::from_roots(&roots, |id| {
            self.search_run(id, LoopStart::Empty, Vec::new(), formulas, &mut results)
                .0
        });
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

    /// The formulas without a result that `id` reads, and the ranges that OFFSET and
    /// INDIRECT chose. The run leaves nothing behind:
    /// it calls none of the app's functions, and what OFFSET and INDIRECT chose is put
    /// back. A read in one of the `watched` areas counts as one of the spill beside it,
    /// although that has given up its cells.
    pub(super) fn search_run(
        &self,
        id: FormulaId,
        start: LoopStart,
        watched: Vec<(CellRange, FormulaId)>,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> (FormulaWork, Vec<CellRange>) {
        let (_, read, chose) = self.search_value(id, start, watched, affected, results);
        (read, chose)
    }

    /// The cells that the spill `anchor` wants as the loop starts.
    pub(super) fn search_size(
        &self,
        anchor: PendingAnchor,
        start: LoopStart,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> Option<CellRange> {
        let (array, ..) = self.search_value(anchor.id, start, Vec::new(), affected, results);
        let array = array?;
        let range = SpillRange::new(anchor.key.local(), array.rows, array.columns)?;
        Some(spill_cells(anchor.key.sheet, range))
    }

    /// One run of the search: the array that a spill gives, what the run read, and the
    /// ranges that it chose.
    fn search_value(
        &self,
        id: FormulaId,
        start: LoopStart,
        watched: Vec<(CellRange, FormulaId)>,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> (Option<EvalMatrix>, FormulaWork, Vec<CellRange>) {
        let chosen = results.spill_pass().chosen.get(id).cloned();
        let running = std::mem::take(&mut results.unfinished);
        results.unfinished.start_search(start);
        results.unfinished.start_watching(watched);

        let spill = self.pending_anchor(id, results);
        let mut pass = EvalPass { affected, results };
        let array = if let Some(anchor) = spill {
            self.eval_anchor_formula(anchor, &mut pass).ok()
        } else {
            _ = self.eval_formula_body(id, &mut pass);
            None
        };

        let mut search = std::mem::replace(&mut results.unfinished, running);
        let entry = results
            .spill_pass()
            .chosen
            .get_or_insert(id, RuntimeReads::default());
        let chose = std::mem::replace(entry, chosen.unwrap_or_default());
        (array, search.take_missing(), chose.ranges)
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
        let mut members = Vec::new();
        while let Some(member) = self.open.pop() {
            members.push(member);
            if member == node {
                break;
            }
        }
        for &member in &members {
            self.is_closed[member] = true;
        }
        if members.len() > 1 || self.reads[node].contains(&node) {
            self.found.push(members);
        }
    }
}
