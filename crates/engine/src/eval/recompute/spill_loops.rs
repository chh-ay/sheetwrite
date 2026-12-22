//! Circular references through the cells of a spill. Without iterative
//! calculation the spills keep their values and one ordinary formula shows 0;
//! with it, the whole loop iterates.

use super::pending_spills::SpillNode;
use super::phases::Phase;
use super::spill_changes::OpenLoop;
use super::spill_walk::SpillPass;
use crate::cells::encode_num;
use crate::eval::{loop_members, FormulaCell, IterationLimits, RunRecords};
use crate::formula_slots::{FormulaId, FormulaWork};
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, Value, KIND_NUMBER};

impl SpillPass<'_> {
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

/// A member of an iterating loop.
struct Sweeper {
    formula: FormulaCell,
    /// Covers every cell it filled or cleared so far.
    extent: Option<SpillRange>,
}

impl Sweeper {
    fn widen(&mut self, range: Option<SpillRange>) {
        self.extent = match (self.extent, range) {
            (Some(extent), Some(other)) => Some(SpillRange {
                row_end: extent.row_end.max(other.row_end),
                col_end: extent.col_end.max(other.col_end),
                ..extent
            }),
            (extent, other) => extent.or(other),
        };
    }
}

impl CellStore {
    /// Called once nothing is pending, so it sees the final sizes. Returns `false`
    /// when no spill is left that may be in a loop.
    pub(super) fn decide_loop(&mut self, pass: &mut SpillPass<'_>) -> bool {
        let Some(open) = pass.take_undecided() else {
            return false;
        };
        if pass.phases.is_finished(open.spill.id) {
            return true;
        }
        // Its size is not known yet, so neither is the loop.
        if self.waits_for_data(open.spill.anchor) {
            self.run_open_readers(&open, false, pass);
            return true;
        }

        let mut members = self.loop_of(open.spill.formula(), pass);
        if members.is_empty() {
            self.run_open_readers(&open, true, pass);
            return true;
        }
        // Each step goes to a loop that leads to this one, so it ends.
        while let Some(earlier) = self.loop_before(&members, pass) {
            members = earlier;
        }
        pass.open_loops.push(open);
        match self.iteration.as_deref().copied() {
            Some(limits) => self.iterate_loop(&members, limits, pass),
            None => self.end_loop(&members, pass),
        }
        true
    }

    fn run_open_readers(&mut self, open: &OpenLoop, runs_itself: bool, pass: &mut SpillPass<'_>) {
        if open.cells.is_empty() {
            return;
        }
        let mut readers = self.spill_readers(open.spill.formula(), &open.cells, pass);
        if runs_itself && readers.closes_loop {
            readers.changed.push(open.spill.id);
        }
        self.forget_changed_ranges(open.spill.anchor.sheet, &open.cells, pass.results);
        self.run_again(readers, pass);
    }

    /// Empty when `formula` is in no loop.
    fn loop_of(&self, formula: FormulaCell, pass: &SpillPass<'_>) -> Vec<FormulaCell> {
        pass.results.runs.as_deref().map_or_else(Vec::new, |runs| {
            self.loop_through(formula, runs, &|id| pass.ignores_changes(id))
        })
    }

    /// `stops` holds for the formulas that end a loop.
    fn loop_through(
        &self,
        formula: FormulaCell,
        runs: &RunRecords,
        stops: &dyn Fn(FormulaId) -> bool,
    ) -> Vec<FormulaCell> {
        let mut readers = self.readers_of(formula, &self.held_cells(formula.cell), runs, stops);
        let Some(inputs) = self.walk_inputs().filter(|_| readers.closes_loop) else {
            return Vec::new();
        };
        readers.changed.append(&mut readers.waiting);
        loop_members(inputs, runs, formula, &readers.changed)
    }

    /// Without the anchor.
    fn held_cells(&self, anchor: AbsCellKey) -> Vec<CellKey> {
        self.sheets[anchor.sheet]
            .spill
            .installed(anchor.local())
            .map_or_else(Vec::new, SpillRange::cells_below_anchor)
    }

    /// An undecided loop that leads to the loop of `members`.
    fn loop_before(
        &self,
        members: &[FormulaCell],
        pass: &SpillPass<'_>,
    ) -> Option<Vec<FormulaCell>> {
        let open = pass.open_loops.iter().map(|open| open.spill);
        for spill in open.chain(pass.dropped.iter().copied()) {
            let is_member = members.iter().any(|member| member.id == spill.id);
            if is_member || pass.phases.is_finished(spill.id) || self.waits_for_data(spill.anchor) {
                continue;
            }
            let readers = self.spill_readers(spill.formula(), &self.held_cells(spill.anchor), pass);
            let leads_here = members.iter().any(|member| {
                readers.changed.contains(&member.id) || readers.waiting.contains(&member.id)
            });
            if leads_here && readers.closes_loop {
                return Some(self.loop_of(spill.formula(), pass));
            }
        }
        None
    }

    /// As Excel does: the last ordinary formula shows 0 and the others calculate
    /// from that. Among spills alone, the first keeps what it gives before the
    /// others spill.
    fn end_loop(&mut self, members: &[FormulaCell], pass: &mut SpillPass<'_>) {
        let last_ordinary = members
            .iter()
            .rev()
            .find(|member| self.spill_node(member.id).is_none());
        let Some(&end) = last_ordinary.or_else(|| members.first()) else {
            return;
        };
        pass.phases.set(end.id, Phase::Finished);
        pass.affected.insert(end.id);
        self.loop_ends.insert(end.id);
        self.circular_revision = self.circular_revision.wrapping_add(1);
        if let Some(spill) = self.spill_node(end.id) {
            self.end_loop_of_spills(spill, members, pass);
            return;
        }
        let was_zero = self.shown_slot(end.cell) == Some((KIND_NUMBER, encode_num(0.0)));
        self.settle_result(end.id, Value::Number(0.0), pass.results);
        if !was_zero {
            let readers = self.spill_readers(end, &[], pass);
            self.run_again(readers, pass);
        }
    }

    /// Runs `end` once without the cells of the other `members`, then them.
    fn end_loop_of_spills(
        &mut self,
        end: SpillNode,
        members: &[FormulaCell],
        pass: &mut SpillPass<'_>,
    ) {
        let mut behind = Vec::with_capacity(members.len());
        for &member in members {
            let mut cells = self.held_cells(member.cell);
            cells.append(&mut pass.take_open_loop(member.id));
            let mut readers = self.spill_readers(member, &cells, pass);
            if member.id != end.id {
                readers.changed.push(member.id);
            }
            behind.push(readers);

            let data = &mut self.sheets[member.cell.sheet];
            data.spill.clear(member.cell.local(), &mut data.cells);
            self.note_changed_cells(member.cell.sheet, &cells, pass);
            self.forget_changed_ranges(member.cell.sheet, &cells, pass.results);
        }
        let outcome = self.refresh_spill(end, None, pass);
        self.publish_spill(end, &outcome, pass);
        for readers in behind {
            self.run_again(readers, pass);
        }
        let readers = self.spill_readers(end.formula(), &outcome.cells, pass);
        self.run_again(readers, pass);
    }

    /// Gauss-Seidel sweeps in row-major order, as Excel iterates.
    fn iterate_loop(
        &mut self,
        members: &[FormulaCell],
        limits: IterationLimits,
        pass: &mut SpillPass<'_>,
    ) {
        let mut sweepers = Vec::with_capacity(members.len());
        self.join_sweep(members, &mut sweepers, pass);
        // The pass limit counts one sweep; the iterations bound the others.
        let work_before = pass.results.spill_work;
        for sweep in 1..=limits.max_iterations() {
            pass.results.sweep = sweep;
            pass.results.spill_work = work_before;
            if self.sweep_loop(&mut sweepers, limits, pass) {
                break;
            }
        }
        pass.results.sweep = 0;
        self.leave_loop(&sweepers, pass);
    }

    /// Returns whether every member joined already.
    fn join_sweep(
        &self,
        members: &[FormulaCell],
        sweepers: &mut Vec<Sweeper>,
        pass: &mut SpillPass<'_>,
    ) -> bool {
        let known = sweepers.len();
        for &formula in members {
            if sweepers.iter().all(|joined| joined.formula != formula) {
                pass.affected.insert(formula.id);
                sweepers.push(Sweeper {
                    formula,
                    extent: None,
                });
            }
        }
        sweepers.len() == known
    }

    /// Calculates each member once. Returns whether the loop has settled.
    fn sweep_loop(
        &mut self,
        sweepers: &mut Vec<Sweeper>,
        limits: IterationLimits,
        pass: &mut SpillPass<'_>,
    ) -> bool {
        let mut has_settled = true;
        let mut resized = Vec::new();
        for sweeper in &mut *sweepers {
            let FormulaCell { id, cell } = sweeper.formula;
            let Some(spill) = self.spill_node(id) else {
                has_settled &= self.sweep_member(cell, pass.affected, pass.results, limits);
                continue;
            };
            let run = self.refresh_spill(spill, None, pass);
            has_settled &= !run.moved;
            sweeper.widen(run.released);
            resized.extend(run.resized.then_some(sweeper.formula));
            self.publish_spill(spill, &run, pass);
            self.forget_changed_ranges(cell.sheet, &run.cells, pass.results);
        }
        // Another size can bring other formulas into the loop.
        for formula in resized {
            let members = self.loop_of(formula, pass);
            has_settled &= self.join_sweep(&members, sweepers, pass);
        }
        has_settled
    }

    fn leave_loop(&mut self, sweepers: &[Sweeper], pass: &mut SpillPass<'_>) {
        let mut inside = FormulaWork::default();
        for sweeper in sweepers {
            inside.insert(sweeper.formula.id);
        }
        pass.dropped.retain(|spill| !inside.contains(spill.id));

        for &Sweeper { formula, extent } in sweepers {
            let mut cells = extent.map_or_else(Vec::new, SpillRange::cells_below_anchor);
            cells.append(&mut self.held_cells(formula.cell));
            cells.append(&mut pass.take_open_loop(formula.id));
            let Some(runs) = pass.results.runs.as_deref() else {
                return;
            };
            let readers = self.readers_of(formula, &cells, runs, &|id| {
                inside.contains(id) || pass.ignores_changes(id)
            });
            self.run_again(readers, pass);
        }
    }

    pub(in crate::eval) fn loops_through_spills(&self) -> Vec<Vec<FormulaCell>> {
        let runs = RunRecords::default();
        let mut loops: Vec<Vec<FormulaCell>> = Vec::new();
        for id in self.loop_ends.ids() {
            let is_listed = loops.iter().flatten().any(|member| member.id == id);
            if let Some(cell) = self.formula_slots.location(id).filter(|_| !is_listed) {
                loops.push(self.loop_through(FormulaCell { id, cell }, &runs, &|_| false));
            }
        }
        loops.retain(|members| !members.is_empty());
        loops
    }

    /// Returns whether an edit or this pass removed any.
    #[cold]
    #[inline(never)]
    pub(super) fn forget_loop_ends(&mut self, affected: &FormulaWork) -> bool {
        let mut has_removed = false;
        for id in std::mem::take(&mut self.loop_ends).ids() {
            if affected.contains(id) || self.formula_slots.get(id).is_none() {
                has_removed = true;
            } else {
                self.loop_ends.insert(id);
            }
        }
        self.circular_revision = self.circular_revision.wrapping_add(u32::from(has_removed));
        has_removed
    }
}
