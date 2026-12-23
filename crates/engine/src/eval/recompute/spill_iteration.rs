//! Iterative calculation of a loop that closes through the cells of a spill.
//!
//! As for a loop without one, Excel runs the formulas of the loop row by row,
//! each reading the latest value of the others, until none moves by more than
//! the maximum change or the limit is reached. A loop with a spill gets one such
//! sweep more: with a limit of 100, one that swings between two states ends in
//! the state after 101.

use super::spill_loops::SpillLoop;
use super::waves::{cells_of, PendingAnchor, PendingAnchors, WavePass};
use crate::eval::*;

/// What a spill shows: its range, and the value of each cell.
type Spilled = (Option<SpillRange>, Vec<Value>);

impl CellStore {
    /// Sweeps a loop whose spills are cleared until it settles, and keeps its
    /// values for the rest of the pass. It starts from 0, so the result doesn't
    /// depend on what the loop held before.
    pub(super) fn iterate_spill_loop(
        &mut self,
        SpillLoop { spills, others, .. }: &SpillLoop,
        limits: IterationLimits,
        pass: &mut WavePass<'_>,
    ) {
        for &id in others {
            self.settle_result(id, Value::Number(0.0), pass.results);
        }
        for &id in spills {
            self.settle_result(id, Value::Blank, pass.results);
        }

        let mut work = FormulaWork::default();
        work.extend(spills.iter().copied());
        let anchors = self.pending_array_anchors(&work);
        let ids = spills.iter().chain(others);
        let mut members: Vec<(AbsCellKey, FormulaId)> = ids
            .filter_map(|&id| Some((self.formula_slots.location(id)?, id)))
            .collect();
        members.sort_unstable_by_key(|(key, _)| (key.sheet.raw(), key.local()));

        for _ in 0..=limits.max_iterations() {
            pass.settle.spill_work = 0;
            if self.sweep_loop(&members, &anchors, limits, pass) {
                break;
            }
        }

        for (key, id) in members {
            pass.settle.looping.insert(id);
            pass.affected.insert(id);
            self.note_spill_change(key.sheet, Vec::new(), Some(key.local()), pass.settle);
        }
    }

    /// Runs each of `members` once. Whether all moved less than `limits` allow.
    fn sweep_loop(
        &mut self,
        members: &[(AbsCellKey, FormulaId)],
        anchors: &PendingAnchors,
        limits: IterationLimits,
        pass: &mut WavePass<'_>,
    ) -> bool {
        let mut converged = true;
        for &(key, id) in members {
            converged &= if anchors.ids.contains(id) {
                let can_be_one_value = anchors.can_be_one_value.contains(id);
                let anchor = PendingAnchor {
                    id,
                    key,
                    can_be_one_value,
                };
                self.sweep_spill(anchor, limits, pass)
            } else {
                self.sweep_member(key, pass.affected, pass.results, limits)
            };
        }
        converged
    }

    /// Runs a spill once in a sweep. Whether its cells moved less than `limits`
    /// allow.
    fn sweep_spill(
        &mut self,
        anchor: PendingAnchor,
        limits: IterationLimits,
        pass: &mut WavePass<'_>,
    ) -> bool {
        let (range_before, before) = self.spilled_by(anchor.key);
        self.settle_array_anchor(anchor, None, pass);
        let (range, after) = self.spilled_by(anchor.key);
        let mut cells = before.iter().zip(&after);
        range == range_before && !cells.any(|(last, next)| limits.moved(last, next))
    }

    fn spilled_by(&self, key: AbsCellKey) -> Spilled {
        let range = self.sheets[key.sheet].spill.installed(key.local());
        let cells = cells_of(self.cells_held_by(key)).map(|cell| self.starting_value(cell));
        (range, cells.collect())
    }
}
