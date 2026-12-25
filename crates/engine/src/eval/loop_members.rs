//! Which formulas are in a loop: those that lead to each other through what they
//! really read.
//!
//! What a loop shows depends on all its members, so they are found together. Each
//! runs once while none of them has a result, and reads the others as at the start
//! of the loop, see [`LoopStart`]. What it reads after that counts. So the members follow from the sheet, not from the order of typing.

use super::unfinished::LoopStart;
use super::EvalPass;
use crate::formula_slots::{FormulaId, FormulaMap, FormulaResults, FormulaWork};
use crate::store::CellStore;

/// What following the reads of some formulas found.
pub(super) struct FoundLoops {
    pub(super) loops: Vec<Vec<FormulaId>>,
    /// Every formula without a result that was met.
    pub(super) met: Vec<FormulaId>,
}

impl CellStore {
    /// The loops that `roots` lead to by what they read, among the formulas of the
    /// pass without a result.
    pub(super) fn loops_from(
        &self,
        roots: &[FormulaId],
        start: LoopStart,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> FoundLoops {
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

        let loops = circles(&reads)
            .into_iter()
            .map(|places| places.into_iter().map(|place| met[place]).collect())
            .collect();
        FoundLoops { loops, met }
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

        let anchor = self.pending_anchor(id, results);
        let mut pass = EvalPass { affected, results };
        if let Some(anchor) = anchor {
            // Only what it read counts, also when it gives an error.
            drop(self.eval_anchor_formula(anchor, &mut pass));
        } else {
            self.eval_formula_body(id, &mut pass);
        }

        let mut search = std::mem::replace(&mut results.unfinished, running);
        let entry = results
            .spill_pass()
            .chosen
            .get_or_insert(id, Default::default());
        *entry = chosen.unwrap_or_default();
        search.take_missing()
    }
}

/// The circles in a graph, given by the nodes that each node reads: its strongly
/// connected components, by Tarjan's algorithm, without the nodes in no circle.
fn circles(reads: &[Vec<usize>]) -> Vec<Vec<usize>> {
    const NEW: usize = usize::MAX;
    let mut found = Vec::new();
    let mut order = vec![NEW; reads.len()];
    let mut lowest = order.clone();
    let mut open = Vec::new();
    let mut is_closed = vec![false; reads.len()];
    let mut count = 0;

    for root in 0..reads.len() {
        let mut path = Vec::new();
        if order[root] == NEW {
            path.push((root, 0));
        }
        while let Some((node, next)) = path.last_mut() {
            let node = *node;
            if *next == 0 {
                order[node] = count;
                lowest[node] = count;
                count += 1;
                open.push(node);
            }
            if let Some(&read) = reads[node].get(*next) {
                *next += 1;
                if order[read] == NEW {
                    path.push((read, 0));
                } else if !is_closed[read] {
                    lowest[node] = lowest[node].min(order[read]);
                } else {
                    // That circle is complete already.
                }
                continue;
            }

            path.pop();
            if let Some(&(parent, _)) = path.last() {
                lowest[parent] = lowest[parent].min(lowest[node]);
            }
            if lowest[node] != order[node] {
                continue;
            }
            let start = open.iter().rposition(|&other| other == node).unwrap_or(0);
            let members = open.split_off(start);
            for &member in &members {
                is_closed[member] = true;
            }
            if members.len() > 1 || reads[node].contains(&node) {
                found.push(members);
            }
        }
    }
    found
}
