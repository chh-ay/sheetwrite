//! Circular references through the cells of a spill, as Excel 16.0 shows
//! them. Without iterative calculation the spills of a loop keep their values
//! and one ordinary formula of it shows 0. With it, the whole loop iterates.
//!
//! A loop is decided once nothing else is pending, so on the final sizes, and
//! before every loop that it leads to.

use super::pending_spills::SpillNode;
use super::spill_changes::OpenLoop;
use super::spill_walk::{PassState, SpillOrder};
use crate::cells::encode_num;
use crate::eval::{loop_members, IterationLimits, LoopMember, RunRecords};
use crate::formula_slots::{FormulaId, FormulaWork};
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, Value, KIND_NUMBER};

impl SpillOrder {
    /// Takes the open loop whose spill comes first in row order, or else a
    /// spill that a formula stopped waiting for.
    fn take_undecided(&mut self) -> Option<OpenLoop> {
        let first = self
            .open_loops
            .iter()
            .enumerate()
            .min_by_key(|(_, open)| {
                let AbsCellKey { sheet, row, column } = open.spill.anchor;
                (sheet, row, column)
            })
            .map(|(position, _)| position);
        match first {
            Some(position) => Some(self.open_loops.swap_remove(position)),
            None => self.dropped.pop().map(|spill| OpenLoop {
                spill,
                cells: Vec::new(),
            }),
        }
    }
}

impl CellStore {
    /// Decides one spill that may be in a loop, once nothing is pending.
    /// When its cells do not lead back to it, the readers left aside when it
    /// settled run again. Returns `false` when no such spill is left.
    pub(super) fn decide_loop(&mut self, pass: &mut PassState<'_>, order: &mut SpillOrder) -> bool {
        let Some(open) = order.take_undecided() else {
            return false;
        };
        if order.finished.contains(open.spill.id) {
            return true;
        }
        // Its size and values are not known yet, so neither is the loop.
        if self.waits_for_data(open.spill.anchor) {
            self.run_open_readers(&open, false, pass, order);
            return true;
        }

        let member = LoopMember {
            id: open.spill.id,
            cell: open.spill.anchor,
        };
        let mut members = self.loop_of(member, pass, order);
        if members.is_empty() {
            self.run_open_readers(&open, true, pass, order);
            return true;
        }
        // Each step goes to a loop that leads to this one, so it ends.
        while let Some(earlier) = self.loop_before(&members, pass, order) {
            members = earlier;
        }
        order.open_loops.push(open);
        match self.iteration.as_deref().copied() {
            Some(limits) => self.iterate_loop(members, limits, pass, order),
            None => self.end_loop(&members, pass, order),
        }
        true
    }

    /// Runs the readers of the cells that `open` has not delivered; the spill
    /// itself too when `runs_itself` and they lead back to it.
    fn run_open_readers(
        &mut self,
        open: &OpenLoop,
        runs_itself: bool,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        if open.cells.is_empty() {
            return;
        }
        let AbsCellKey { sheet, .. } = open.spill.anchor;
        let mut readers =
            self.spill_readers(open.spill.id, open.spill.anchor, &open.cells, pass, order);
        if runs_itself && readers.closes_loop {
            readers.changed.push(open.spill.id);
        }
        self.forget_changed_ranges(sheet, &open.cells, pass.results);
        self.run_again(readers, pass, order);
    }

    /// The loops through `member`, on the cells its spill holds now; empty
    /// when it is in none.
    fn loop_of(
        &self,
        member: LoopMember,
        pass: &PassState<'_>,
        order: &SpillOrder,
    ) -> Vec<LoopMember> {
        let Some(runs) = pass.results.runs.as_deref() else {
            return Vec::new();
        };
        self.loop_through(member, runs, |id| {
            order.still_runs(id, pass) || order.finished.contains(id)
        })
    }

    /// [`Self::loop_of`] without a pass: `stops` holds for the formulas that
    /// end a loop.
    pub(in crate::eval) fn loop_through(
        &self,
        member: LoopMember,
        runs: &RunRecords,
        stops: impl Fn(FormulaId) -> bool,
    ) -> Vec<LoopMember> {
        let held = self.held_cells(member.cell);
        let mut readers = self.readers_of(member.id, member.cell, &held, runs, stops);
        let Some(inputs) = self.walk_inputs().filter(|_| readers.closes_loop) else {
            return Vec::new();
        };
        readers.changed.append(&mut readers.waiting);
        loop_members(inputs, runs, member, &readers.changed)
    }

    /// The cells besides `anchor` that its spill fills.
    fn held_cells(&self, anchor: AbsCellKey) -> Vec<CellKey> {
        self.sheets[anchor.sheet]
            .spill
            .installed(anchor.local())
            .into_iter()
            .flat_map(|range| range.cell_keys())
            .filter(|&cell| cell != anchor.local())
            .collect()
    }

    /// Another undecided loop that leads to the loop of `members`.
    fn loop_before(
        &self,
        members: &[LoopMember],
        pass: &PassState<'_>,
        order: &SpillOrder,
    ) -> Option<Vec<LoopMember>> {
        let runs = pass.results.runs.as_deref()?;
        let undecided = order.open_loops.iter().map(|open| open.spill);
        undecided
            .chain(order.dropped.iter().copied())
            .filter(|spill| {
                !order.finished.contains(spill.id)
                    && !self.waits_for_data(spill.anchor)
                    && members.iter().all(|member| member.id != spill.id)
            })
            .find_map(|spill| {
                let other = LoopMember {
                    id: spill.id,
                    cell: spill.anchor,
                };
                let held = self.held_cells(other.cell);
                let readers = self.readers_of(other.id, other.cell, &held, runs, |id| {
                    order.still_runs(id, pass) || order.finished.contains(id)
                });
                let leads_here = members.iter().any(|member| {
                    readers.changed.contains(&member.id) || readers.waiting.contains(&member.id)
                });
                let earlier = if leads_here && readers.closes_loop {
                    self.loop_of(other, pass, order)
                } else {
                    Vec::new()
                };
                (!earlier.is_empty()).then_some(earlier)
            })
    }

    /// Ends a loop where Excel does: its last ordinary formula shows 0, and
    /// the others calculate from that 0. In a loop of nothing but spills the
    /// first one keeps what it gives before the others spill.
    fn end_loop(
        &mut self,
        members: &[LoopMember],
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let last_ordinary = members
            .iter()
            .rev()
            .find(|member| self.spill_node(member.id).is_none());
        let Some(&end) = last_ordinary.or(members.first()) else {
            return;
        };
        order.finished.insert(end.id);
        pass.affected.insert(end.id);
        self.loop_ends.insert(end.id);
        self.circular_revision = self.circular_revision.wrapping_add(1);
        if let Some(spill) = self.spill_node(end.id) {
            self.end_loop_of_spills(spill, members, pass, order);
            return;
        }
        let zero = (KIND_NUMBER, encode_num(0.0));
        let is_zero = self.shown_slot(end.cell) == Some(zero);
        self.settle_result(end.id, Value::Number(0.0), pass.results);
        if !is_zero {
            let readers = self.spill_readers(end.id, end.cell, &[], pass, order);
            self.run_again(readers, pass, order);
        }
    }

    /// Runs `end` once without the cells the other `members` spill into. They
    /// and their readers then run on its result.
    fn end_loop_of_spills(
        &mut self,
        end: SpillNode,
        members: &[LoopMember],
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let mut behind = Vec::with_capacity(members.len());
        for member in members {
            let mut cells = self.held_cells(member.cell);
            cells.extend(order.take_open_loop(member.id));
            let mut readers = self.spill_readers(member.id, member.cell, &cells, pass, order);
            if member.id != end.id {
                readers.changed.push(member.id);
            }
            behind.push(readers);

            let sheet = member.cell.sheet;
            let data = &mut self.sheets[sheet];
            data.spill.clear(member.cell.local(), &mut data.cells);
            data.formulas.mark_cells_dirty(cells.iter().copied());
            self.record_recalculated_cells(sheet, &cells);
            self.forget_changed_ranges(sheet, &cells, pass.results);
            order.changed_sheets.insert(sheet);
        }
        let outcome = self.refresh_spill(end, None, pass, order);
        self.publish_spill(end, &outcome, pass, order);
        for readers in behind {
            self.run_again(readers, pass, order);
        }
        let readers = self.spill_readers(end.id, end.anchor, &outcome.cells, pass, order);
        self.run_again(readers, pass, order);
    }

    /// Calculates the members in turn, each from the latest values of the
    /// others, until none moves by more than the maximum change or the
    /// iterations are spent. Then the formulas behind the loop follow.
    fn iterate_loop(
        &mut self,
        mut members: Vec<LoopMember>,
        limits: IterationLimits,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        for member in &members {
            pass.affected.insert(member.id);
        }
        let mut changed: Vec<(AbsCellKey, Vec<CellKey>)> = Vec::new();
        // The pass limit counts one sweep; the iterations bound the others.
        let work_before = order.spill_work;
        for _ in 0..limits.max_iterations() {
            order.spill_work = work_before;
            let mut converged = true;
            let mut resized = Vec::new();
            for &member in &members {
                let Some(spill) = self.spill_node(member.id) else {
                    converged &=
                        self.sweep_member(member.cell, pass.affected, pass.results, limits);
                    continue;
                };
                let run = self.refresh_spill(spill, None, pass, order);
                converged &= !run.moved;
                if run.resized {
                    resized.push(member);
                }
                self.publish_spill(spill, &run, pass, order);
                self.forget_changed_ranges(member.cell.sheet, &run.cells, pass.results);
                changed.push((member.cell, run.cells));
            }
            // Another size can bring other formulas into the loop.
            let known = members.len();
            for member in resized {
                for joined in self.loop_of(member, pass, order) {
                    if !members.iter().any(|other| other.id == joined.id) {
                        pass.affected.insert(joined.id);
                        members.push(joined);
                    }
                }
            }
            if converged && members.len() == known {
                break;
            }
        }
        self.leave_loop(&members, changed, pass, order);
    }

    /// Lets the formulas that read an iterated loop, and are not in it, run.
    fn leave_loop(
        &mut self,
        members: &[LoopMember],
        mut changed: Vec<(AbsCellKey, Vec<CellKey>)>,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let mut inside = FormulaWork::default();
        for member in members {
            inside.insert(member.id);
        }
        order
            .open_loops
            .retain(|open| !inside.contains(open.spill.id));
        order.dropped.retain(|spill| !inside.contains(spill.id));

        changed
            .sort_unstable_by_key(|&(AbsCellKey { sheet, row, column }, _)| (sheet, row, column));
        for member in members {
            let first = changed.partition_point(|&(AbsCellKey { sheet, row, column }, _)| {
                let LoopMember { cell, .. } = *member;
                (sheet, row, column) < (cell.sheet, cell.row, cell.column)
            });
            let mut cells: Vec<CellKey> = changed[first..]
                .iter()
                .take_while(|(anchor, _)| *anchor == member.cell)
                .flat_map(|(_, cells)| cells.iter().copied())
                .collect();
            cells.sort_unstable();
            cells.dedup();
            let Some(runs) = pass.results.runs.as_deref() else {
                return;
            };
            let readers = self.readers_of(member.id, member.cell, &cells, runs, |id| {
                inside.contains(id) || order.still_runs(id, pass) || order.finished.contains(id)
            });
            self.run_again(readers, pass, order);
        }
    }

    /// The circular references that run through a spill, for the host.
    pub(in crate::eval) fn loops_through_spills(&self) -> Vec<Vec<LoopMember>> {
        let runs = RunRecords::default();
        let mut loops: Vec<Vec<LoopMember>> = Vec::new();
        for id in self.loop_ends.ids() {
            let is_listed = loops.iter().flatten().any(|member| member.id == id);
            if let Some(cell) = self.formula_slots.location(id).filter(|_| !is_listed) {
                loops.push(self.loop_through(LoopMember { id, cell }, &runs, |_| false));
            }
        }
        loops.retain(|members| !members.is_empty());
        loops
    }

    /// Forgets which formulas ended a loop, of those that `affected`
    /// recalculates and those an edit removed. Returns whether there were any.
    #[cold]
    #[inline(never)]
    pub(super) fn forget_loop_ends(&mut self, affected: &FormulaWork) -> bool {
        let stale: Vec<FormulaId> = self
            .loop_ends
            .ids()
            .filter(|&id| affected.contains(id) || self.formula_slots.get(id).is_none())
            .collect();
        if stale.is_empty() {
            return false;
        }
        for id in stale {
            self.loop_ends.remove(id);
        }
        self.circular_revision = self.circular_revision.wrapping_add(1);
        true
    }
}
