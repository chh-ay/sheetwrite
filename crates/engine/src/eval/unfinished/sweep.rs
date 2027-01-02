//! How a loop iterates: its members are swept row by row until none of them moves by
//! more than the maximum change, or the rounds are spent.
//!
//! A sweep is an entry on the stack of unfinished formulas. A member that reads a
//! formula without a result puts that one on top. The sweep waits below it, keeps its
//! place, and goes on with the same member. So no sweep starts within another one, and
//! a long chain of loops needs no call stack.
//!
//! What runs above a sweep can lead back to one of its members. Then it is in the loop
//! too, and joins it. In a loop without a spill, it is swept along from there. A loop
//! with a spill starts over with all its members, because there the values that it
//! starts from count: after the round, or at once if a whole sweep joined it. The
//! member that runs waits for a formula of that sweep, so the round would never end.
//!
//! This ends: a loop only starts over when a formula joined that wasn't in it, and
//! nothing takes a loop apart. In between, each formula above a sweep gets its result
//! once.

use rustc_hash::FxHashSet;

use super::{EvalPass, Unfinished, UnfinishedFormulas};
use crate::eval::iteration::IterationLimits;
use crate::eval::recompute::{OpenLoop, SpilledValues};
use crate::formula_slots::{FormulaId, FormulaResults, FormulaWork};
use crate::sorting::{sort_by_key96, sort_cells_row_major};
use crate::store::circular::SpillLoop;
use crate::store::CellStore;
use crate::types::{AbsCellKey, EvalResult};

pub(super) struct Sweep {
    /// Row by row, as Excel sweeps them.
    members: Vec<FormulaId>,
    next: usize,
    limits: IterationLimits,
    rounds_left: u32,
    /// Whether a member moved in this round.
    has_moved: bool,
    /// Whether another loop took over the members.
    is_over: bool,
    through_spill: Option<SpillSweep>,
}

/// What only the sweep of a loop with a spill needs.
struct SpillSweep {
    open: OpenLoop,
    /// The group of the loop that is swept below this one.
    enclosing: Option<usize>,
    joined: Vec<FormulaId>,
    /// What the spill showed that runs above the sweep, as its next member.
    before: Option<SpilledValues>,
}

impl Sweep {
    pub(super) fn members(&self) -> &[FormulaId] {
        &self.members
    }

    /// The formulas that joined a loop with a spill since it started.
    fn joined(&self) -> Vec<FormulaId> {
        let loop_ = self.through_spill.as_ref();
        loop_.map_or_else(Vec::new, |known| known.joined.clone())
    }
}

impl UnfinishedFormulas {
    /// The place of the sweep that `id` is a member of.
    fn sweep_of(&self, id: FormulaId) -> Option<usize> {
        self.swept.get(id).copied().flatten()
    }

    pub(super) fn is_member(&self, id: FormulaId) -> bool {
        self.sweep_of(id).is_some()
    }

    /// The running formula read the member `id` of a sweep, so everything above that
    /// sweep joins it. `false` when that rests on a guess, which is refuted then.
    pub(super) fn join_sweep_of(&mut self, id: FormulaId) -> bool {
        let Some(place) = self.sweep_of(id) else {
            return true;
        };
        // What is below the running formula joined with it.
        let running = self.stack.last().filter(|top| top.sweep.is_none());
        if running.is_some_and(|top| self.sweep_of(top.id) == Some(place)) {
            return true;
        }
        let above = &self.stack[place + 1..];
        let guess = above
            .iter()
            .position(|entry| entry.is_started && entry.guess.is_some());
        if let Some(at) = guess {
            self.refuted_guess = Some(place + 1 + at);
            return false;
        }
        if above.is_empty() {
            return true;
        }

        let mut joining = self.take_started_from(place + 1);
        joining.extend(self.open_loop.drain());
        // A member that runs above its sweep is in it already.
        joining.retain(|&joined| {
            let mark = self.swept.get_or_insert(joined, None);
            mark.replace(place) != Some(place)
        });
        if let Some(sweep) = &mut self.stack[place].sweep {
            match &mut sweep.through_spill {
                Some(loop_) => loop_.joined.extend(joining),
                None => self.joining.extend(joining),
            }
        }
        true
    }

    /// What is on the stack from `place` on is one loop, which is swept once the formula
    /// at `place` ends. The running formula closed it. All that it reads of this loop
    /// afterwards changes nothing.
    pub(super) fn open_loop_from(&mut self, place: usize) {
        let running = self.stack.last();
        if running.is_some_and(|top| {
            top.loop_from.is_some_and(|from| from <= place) && self.open_loop.contains(&top.id)
        }) {
            return;
        }

        let formulas = self.take_started_from(place);
        self.open_loop.extend(formulas);
        if let Some(top) = self.stack.last_mut() {
            top.loop_from = Some(place);
        }
    }

    /// The formulas that have started from `place` on, and those in the sweeps there.
    /// These sweeps are over.
    fn take_started_from(&mut self, place: usize) -> Vec<FormulaId> {
        let mut found = Vec::new();
        for entry in &mut self.stack[place..] {
            match &mut entry.sweep {
                Some(sweep) if !sweep.is_over => {
                    sweep.is_over = true;
                    found.extend(sweep.members.iter().copied());
                    found.extend(sweep.joined());
                }
                None if entry.is_started => found.push(entry.id),
                Some(_) | None => {}
            }
        }

        let is_below = |mark: Option<usize>| mark.is_some_and(|sweep| sweep < place);
        let joining = std::mem::take(&mut self.joining);
        for id in joining {
            if is_below(self.sweep_of(id)) {
                self.joining.push(id);
            } else {
                found.push(id);
            }
        }
        for &id in &found {
            let mark = self.swept.get_or_insert(id, None);
            *mark = mark.filter(|&sweep| sweep < place);
        }
        found
    }

    fn is_in_open_loop(&self, id: FormulaId) -> bool {
        self.open_loop.contains(&id)
    }

    /// The place of the lowest formula that waits for the open loop.
    fn open_loop_start(&self) -> Option<usize> {
        let is_head = |entry: &Unfinished| entry.is_started && self.open_loop.contains(&entry.id);
        self.stack.iter().position(is_head)
    }

    /// Takes `id` out of the open loop. Whether it was in it.
    pub(super) fn leave_open_loop(&mut self, id: FormulaId) -> bool {
        self.open_loop.remove(&id)
    }

    /// Takes `id`, which left the stack without a result, out of every loop.
    pub(super) fn leave_loops(&mut self, id: FormulaId) {
        self.open_loop.remove(&id);
        self.joining.retain(|&joined| joined != id);
        if self.is_member(id) {
            self.leave(&[id]);
        }
    }

    fn leave(&mut self, formulas: &[FormulaId]) {
        for &id in formulas {
            *self.swept.get_or_insert(id, None) = None;
        }
    }

    /// Whether the result of `id` can still change with a loop that has no spill.
    pub(super) fn waits_for_sweep(&self, id: FormulaId) -> bool {
        let of_place = |place: usize| self.stack[place].sweep.as_ref();
        self.open_loop.contains(&id)
            || self
                .sweep_of(id)
                .and_then(of_place)
                .is_some_and(|sweep| sweep.through_spill.is_none())
    }

    /// The running formula read `id`, whose result still waits for a loop, so it is in
    /// that loop. `false` when that rests on a guess, which is refuted then.
    pub(super) fn join_loop_of(&mut self, id: FormulaId) -> bool {
        if !self.open_loop.contains(&id) {
            return self.join_sweep_of(id);
        }
        let Some(start) = self.open_loop_start() else {
            return true;
        };
        self.refuted_guess = self.guess_after(self.stack[start].id);
        if self.refuted_guess.is_some() {
            return false;
        }
        self.open_loop_from(start);
        true
    }

    /// The place of the sweep through a spill that `id` joined.
    fn spill_sweep_joined_by(&self, id: FormulaId) -> Option<usize> {
        let took_in = |sweep: &Sweep| {
            sweep
                .through_spill
                .as_ref()?
                .joined
                .contains(&id)
                .then_some(())
        };
        self.stack
            .iter()
            .rposition(|entry| entry.sweep.as_deref().and_then(took_in).is_some())
    }

    fn push_sweep(&mut self, sweep: Sweep) {
        let place = self.stack.len();
        for &id in &sweep.members {
            *self.swept.get_or_insert(id, None) = Some(place);
        }
        let id = sweep.members[0];
        self.stack.push(Unfinished {
            id,
            is_started: true,
            guess: None,
            led_back: FxHashSet::default(),
            guess_below: self.guess_under(place),
            loop_from: None,
            pulled_before: 0,
            host_calls: Vec::new(),
            sweep: Some(Box::new(sweep)),
        });
    }

    fn top_sweep(&mut self) -> &mut Sweep {
        let top = self.stack.last_mut();
        top.and_then(|entry| entry.sweep.as_deref_mut())
            .expect("a sweep goes on only while it is on top")
    }

    fn pop_sweep(&mut self) -> Sweep {
        let top = self.stack.pop().and_then(|entry| entry.sweep);
        let sweep = *top.expect("a sweep ends only while it is on top");
        if !sweep.is_over {
            self.leave(sweep.members());
            self.leave(&sweep.joined());
        }
        sweep
    }
}

impl CellStore {
    /// `id` has ended. If it was the lowest formula of the open loop, the loop is swept
    /// now, before anything goes on that reads it.
    pub(in crate::eval) fn sweep_open_loop(&self, id: FormulaId, results: &mut FormulaResults) {
        let unfinished = &mut results.unfinished;
        if !unfinished.is_in_open_loop(id) || unfinished.open_loop_start().is_some() {
            return;
        }
        let Some(limits) = self.circular.limits() else {
            return;
        };
        // A spill whose cells are there already has its result.
        let open: FxHashSet<FormulaId> = std::mem::take(&mut unfinished.open_loop);
        let mut waiting = FormulaWork::default();
        waiting.extend(open.into_iter().filter(|&id| results.pulled(id).is_some()));
        // They ran in the order of their reads. Excel sweeps row by row, from what they
        // showed before.
        let members = self.in_rows(&waiting);
        for &member in &members {
            if let Some(start) = self.formula_slots.location(member) {
                results.pull(member, self.starting_value(start));
            }
        }
        if !members.is_empty() {
            results.unfinished.push_sweep(Sweep {
                members,
                next: 0,
                limits,
                rounds_left: limits.max_iterations(),
                has_moved: false,
                is_over: false,
                through_spill: None,
            });
        }
    }

    /// Sweeps the loop `open`, whose members hold the values that they start from.
    pub(in crate::eval) fn sweep_spill_loop(
        &mut self,
        open: OpenLoop,
        limits: IterationLimits,
        results: &mut FormulaResults,
    ) {
        let enclosing = results.spill_pass().waits.sweep_group_of(&open.formulas);
        let rounds_left = self.start_spill_loop(&open, limits, results);
        results.unfinished.push_sweep(Sweep {
            members: open.formulas.clone(),
            next: 0,
            limits,
            rounds_left,
            has_moved: false,
            is_over: false,
            through_spill: Some(SpillSweep {
                open,
                enclosing,
                joined: Vec::new(),
                before: None,
            }),
        });
    }

    /// Goes on with the sweep on top of the stack: runs its next member, or ends the
    /// round.
    pub(super) fn advance_sweep(
        &mut self,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let limits = results.unfinished.top_sweep().limits;
        self.take_joined(results);
        if self.is_top_sweep_over(results) {
            let place = results.unfinished.stack.len() - 1;
            let member = results.unfinished.stack[place].id;
            self.drop_from(place, results.pulled_count(), affected, results);
            if let Some(below) = results.unfinished.spill_sweep_joined_by(member) {
                self.drop_from(below + 1, results.pulled_count(), affected, results);
                self.start_over(limits, results);
            }
            return;
        }
        let sweep = results.unfinished.top_sweep();
        let Some(&id) = sweep.members.get(sweep.next) else {
            self.end_round(limits, affected, results);
            return;
        };

        let is_spill = sweep.through_spill.is_some() && self.pending_anchor(id, results).is_some();
        let has_moved = if is_spill {
            self.sweep_spill(id, limits, results)
        } else {
            self.sweep_formula(id, limits, affected, results)
        };
        if let Some(moved) = has_moved {
            let sweep = results.unfinished.top_sweep();
            sweep.has_moved |= moved;
            sweep.next += 1;
        }
    }

    /// Runs the member `id` once. Whether it moved by more than the maximum change;
    /// `None` when it lacks a value and has to run again.
    fn sweep_formula(
        &mut self,
        id: FormulaId,
        limits: IterationLimits,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Option<bool> {
        let unfinished = &mut results.unfinished;
        let top = unfinished.stack.last_mut()?;
        unfinished.calls_made = 0;
        unfinished.host_calls = std::mem::take(&mut top.host_calls);
        let next = self.eval_formula_body(id, &mut EvalPass { affected, results });
        let unfinished = &mut results.unfinished;
        if !unfinished.is_run_complete() {
            if let Some(top) = unfinished.stack.last_mut() {
                top.host_calls = std::mem::take(&mut unfinished.host_calls);
            }
            self.settle_stack(affected, results);
            return None;
        }

        unfinished.forget_host_calls();
        if let Some(current) = results.pulled_mut(id) {
            let has_moved = limits.moved(current, &next);
            *current = next;
            return Some(has_moved);
        }
        let current = self.value_now(id);
        self.settle_result(id, next.clone(), results);
        Some(limits.moved(&current, &next))
    }

    /// Puts the member `id`, a spill, on top of its sweep, and compares its cells once
    /// it has run.
    fn sweep_spill(
        &self,
        id: FormulaId,
        limits: IterationLimits,
        results: &mut FormulaResults,
    ) -> Option<bool> {
        let shown = self.spilled_values(id);
        let loop_ = results.unfinished.top_sweep().through_spill.as_mut()?;
        if let Some((area_before, before)) = loop_.before.take() {
            let (area, after) = shown;
            let mut cells = before.iter().zip(&after);
            let has_moved = cells.any(|(last, next)| limits.moved(last, next));
            return Some(has_moved || area != area_before);
        }

        loop_.before = Some(shown);
        results.unsettle(id);
        results.unfinished.push(id, None);
        None
    }

    /// Ends a round: the next one begins, or the loop keeps the values it has.
    fn end_round(
        &mut self,
        limits: IterationLimits,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let sweep = results.unfinished.top_sweep();
        let joined = sweep.joined();
        sweep.rounds_left -= 1;
        sweep.next = 0;
        let goes_on = std::mem::take(&mut sweep.has_moved) && sweep.rounds_left > 0;
        if goes_on {
            // What a formula reads can change with the values.
            if !joined.is_empty() {
                self.start_over(limits, results);
            }
            return;
        }
        let sweep = results.unfinished.pop_sweep();
        if let Some(loop_) = sweep.through_spill {
            results.spill_pass().waits.swept = loop_.enclosing;
            self.note_swept(&loop_.open.formulas, results);
            if self.circular.is_iterating() {
                self.end_spill_loop(loop_.open, affected, results);
            } else {
                self.end_ring(loop_.open, sweep.rounds_left > 0, affected, results);
            }
            return;
        }

        // From the last one that waits on, so that none has to move up.
        let mut members = sweep.members.clone();
        sort_by_key96(&mut members, |&id| {
            let place = results.pulled_place(id);
            u128::from(place.map_or(u32::MAX, |at| u32::MAX - at))
        });
        for id in members {
            if let Some(value) = results.take_pulled(id) {
                self.settle_result(id, value, results);
            }
        }
        self.circular.add_spill_loop(SpillLoop {
            formulas: sweep.members,
            wanted: Some(Vec::new()),
        });
    }

    /// Sweeps the loop through a spill on top from its start again, with all that joined
    /// it.
    fn start_over(&mut self, limits: IterationLimits, results: &mut FormulaResults) {
        let sweep = results.unfinished.pop_sweep();
        let loop_ = sweep
            .through_spill
            .expect("only a loop through a spill starts over");
        results.spill_pass().waits.swept = loop_.enclosing;
        let formulas = [loop_.open.formulas, loop_.joined].concat();
        let all = self.swept_as_one(&formulas, results);
        let open = self.open_loop(all, results);
        self.sweep_spill_loop(open, limits, results);
    }

    /// Ends a sweep that left the stack before its loop had settled.
    pub(super) fn leave_sweep(
        &self,
        sweep: Sweep,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        if !sweep.is_over {
            results.unfinished.leave(sweep.members());
            results.unfinished.leave(&sweep.joined());
        }
        if let Some(loop_) = sweep.through_spill {
            results.spill_pass().waits.swept = loop_.enclosing;
            self.leave_spill_loop(&loop_.open.formulas, affected, results);
        } else if !sweep.is_over {
            let joining = std::mem::take(&mut results.unfinished.joining);
            results.unfinished.leave(&joining);
            for id in sweep.members.into_iter().chain(joining) {
                results.unsettle(id);
            }
        }
    }

    /// Whether the sweep on top can't go on: another loop took over its members, or one
    /// of them has to start again.
    fn is_top_sweep_over(&self, results: &mut FormulaResults) -> bool {
        let sweep = results.unfinished.top_sweep();
        if sweep.is_over || sweep.through_spill.is_none() {
            return sweep.is_over;
        }
        let members = sweep.members.clone();
        let waits = &results.spill_pass().waits;
        !members.iter().all(|&id| waits.is_fixed(id))
    }

    /// Puts the formulas that joined the sweep on top among its members. One above the
    /// member that runs has had its turn in this round.
    fn take_joined(&self, results: &mut FormulaResults) {
        let unfinished = &mut results.unfinished;
        if unfinished.joining.is_empty() {
            return;
        }
        let joined = std::mem::take(&mut unfinished.joining);
        let sweep = unfinished.top_sweep();
        let place = |id: FormulaId| self.formula_slots.location(id).map(row_key);
        for id in joined {
            let at = sweep
                .members
                .partition_point(|&member| place(member) < place(id));
            sweep.members.insert(at, id);
            sweep.next += usize::from(at <= sweep.next);
        }
    }

    /// What `id` shows now.
    fn value_now(&self, id: FormulaId) -> EvalResult {
        let cell = self.formula_slots.location(id);
        cell.map_or(EvalResult::Blank, |key| self.starting_value(key))
    }

    /// The formulas of `work` row by row, as Excel sweeps a loop.
    pub(in crate::eval) fn in_rows(&self, work: &FormulaWork) -> Vec<FormulaId> {
        let mut cells: Vec<AbsCellKey> = work.keys(&self.formula_slots).collect();
        sort_cells_row_major(&mut cells);
        self.formula_ids(&cells).collect()
    }
}

const fn row_key(cell: AbsCellKey) -> (u32, u32, u32) {
    (cell.sheet.raw(), cell.row, cell.column)
}
