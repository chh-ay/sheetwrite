//! Which formulas are in a loop: those that lead to each other through what they
//! really read.
//!
//! What a loop shows depends on all its members, so they are found together. Each
//! runs once while none of them has a result, and reads the others as at the start
//! of the loop, see [`LoopStart`]. What it reads after that counts. So the members
//! follow from the sheet, not from the order of typing.

mod listed;

use super::matrix::EvalMatrix;
use super::recompute::PendingAnchor;
use super::reference::RuntimeReads;
use super::unfinished::{CoveredCell, LoopStart};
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
        run: &mut dyn FnMut(FormulaId) -> FormulaWork,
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
            let new = |&reader: &usize| leads_there.insert(self.formulas[reader]);
            found.extend(readers[at].iter().copied().filter(new));
        }
        let mut apart = FormulaWork::default();
        apart.extend(resting.ids().filter(|&id| !leads_there.contains(id)));
        apart
    }

    /// What `members` read that isn't one of them, each with the member.
    pub(super) fn beside<'a>(
        &'a self,
        members: &'a FormulaWork,
    ) -> impl Iterator<Item = (FormulaId, FormulaId)> + 'a {
        let own = self.formulas.iter().zip(&self.reads);
        own.filter(|&(&id, _)| members.contains(id))
            .flat_map(move |(&id, reads)| reads.iter().map(move |&at| (id, self.formulas[at])))
            .filter(|&(_, read)| !members.contains(read))
    }
}

/// What a run of the search shows about a formula.
pub(super) struct SearchRun {
    /// The array that a spill gives.
    array: Option<EvalMatrix>,
    /// The formulas without a result that it reads.
    pub(super) read: FormulaWork,
    /// The ranges that OFFSET and INDIRECT chose.
    pub(super) chose: Vec<CellRange>,
    pub(super) covered: Vec<CoveredCell>,
}

impl CellStore {
    /// Whether a run of the spill `id` reads one of the cells `own` that it wants, by a
    /// reference written in it. One in a branch that isn't taken is not read.
    pub(super) fn reads_own_cells(
        &mut self,
        id: FormulaId,
        own: CellRange,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        self.reads_written(id, own) && self.run_reads(id, own, affected, results)
    }

    /// Whether the spill `id`, which has just run, read one of the cells `own` that it
    /// fills, because OFFSET or INDIRECT chose it.
    pub(super) fn chose_own_cells(
        &mut self,
        id: FormulaId,
        own: CellRange,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let chosen = results.spill_pass().chosen.get(id);
        chosen.is_some_and(|reads| reads.ranges.iter().any(|range| range.meets(own)))
            && self.run_reads(id, own, affected, results)
    }

    /// Whether a run of the spill `id`, which has given up its cells, reads one of `own`.
    fn run_reads(
        &mut self,
        id: FormulaId,
        own: CellRange,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let watched = vec![(own, id)];
        let covered = self.cover(id, &watched);
        let mut pass = EvalPass { affected, results };
        let run = self.search_run(id, LoopStart::Shown, (watched, covered), &mut pass);
        self.uncover(run.covered);
        run.read.contains(id)
    }

    /// The cells that the spill `anchor` wants as the loop starts, unless a filled cell
    /// keeps it out.
    pub(super) fn search_size(
        &self,
        anchor: PendingAnchor,
        start: LoopStart,
        pass: &mut EvalPass<'_>,
    ) -> Option<CellRange> {
        let run = self.search_run(anchor.id, start, Default::default(), pass);
        // A size that rests on the spill itself is none. Excel has a formula that reads
        // the cell below such a spill outside the loop.
        if run.read.contains(anchor.id) {
            return None;
        }
        let array = run.array?;
        let range = SpillRange::new(anchor.key.local(), array.rows, array.columns)?;
        self.if_free(anchor.key.sheet, range)
    }

    /// Runs `id` only to see what it reads. The run leaves nothing behind: it calls none
    /// of the app's functions, and what OFFSET and INDIRECT chose is put back. A read in
    /// one of the `watched` areas counts as one of the spill beside it, although that
    /// has given up its cells.
    pub(super) fn search_run(
        &self,
        id: FormulaId,
        start: LoopStart,
        (watched, covered): (Vec<(CellRange, FormulaId)>, Vec<CoveredCell>),
        pass: &mut EvalPass<'_>,
    ) -> SearchRun {
        let results = &mut *pass.results;
        let chosen = results.spill_pass().chosen.get(id).cloned();
        let running = std::mem::take(&mut results.unfinished);
        results.unfinished.start_search(start);
        results.unfinished.start_watching(watched, covered);

        let spill = self.pending_anchor(id, results);
        let array = if let Some(anchor) = spill {
            self.eval_anchor_formula(anchor, pass).ok()
        } else {
            _ = self.eval_formula_body(id, pass);
            None
        };

        let results = &mut *pass.results;
        let mut search = std::mem::replace(&mut results.unfinished, running);
        let entry = results
            .spill_pass()
            .chosen
            .get_or_insert(id, RuntimeReads::default());
        let chose = std::mem::replace(entry, chosen.unwrap_or_default());
        SearchRun {
            array,
            read: search.take_missing(),
            chose: chose.ranges,
            covered: search.take_covered(),
        }
    }
}

/// The circles in a graph, given by the nodes that each node reads: its strongly
/// connected components, by Tarjan's algorithm, without the nodes in no circle.
pub(super) fn circles(reads: &[Vec<usize>]) -> Vec<Vec<usize>> {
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
