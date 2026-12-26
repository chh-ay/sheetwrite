//! Formulas put aside because they read a formula without a result, which
//! OFFSET, INDIRECT and a spill's formula can.
//!
//! A formula never calculates another one, so a chain needs no call stack. The
//! run goes on with a placeholder, to meet everything else that is missing, and
//! its result is thrown away. The missing formulas run from a list, and then
//! the formula runs again.

use super::custom::CustomArgument;
use super::recompute::{PendingAnchor, SpillResult};
use super::{iteration, EvalPass};
use crate::calculate::formula_slots::FormulaId;
use crate::calculate::formula_slots::FormulaResults;
use crate::calculate::formula_slots::FormulaWork;
use crate::store::CellStore;
use crate::value::types::AbsCellKey;
use crate::value::types::EvalResult;
use crate::value::types::Value;

const PLACEHOLDER: EvalResult = Value::Number(0.0);

struct Unfinished {
    id: FormulaId,
    /// Runs again once the formulas above it are finished.
    is_started: bool,
    /// Read after a placeholder, so perhaps not read at all.
    is_guess: bool,
    /// How many results waited to be written when it started.
    pulled_before: usize,
    host_calls: Vec<HostCall>,
}

/// What one run of a formula gave.
enum Run {
    Value(EvalResult),
    Spill(PendingAnchor, SpillResult),
}

struct HostCall {
    name: String,
    arguments: Vec<CustomArgument>,
    result: Value,
}

#[derive(Default)]
pub(crate) struct UnfinishedFormulas {
    stack: Vec<Unfinished>,
    /// Entries below belong to an outer [`CellStore::finish_missing`].
    floor: usize,
    missing: FormulaWork,
    /// The guess on the stack without which the running formula would not read
    /// a formula that waits for it. It stays set until [`CellStore::advance_top`]
    /// of the level that holds the guess has dropped it.
    refuted_guess: Option<usize>,
    /// What the running formula asked the host, in this run and the ones
    /// before it, and how many of these calls this run has made.
    host_calls: Vec<HostCall>,
    calls_made: usize,
}

impl UnfinishedFormulas {
    /// Whether the running formula has read nothing without a result.
    #[inline]
    pub(super) const fn is_run_complete(&self) -> bool {
        self.missing.is_empty() && self.refuted_guess.is_none()
    }

    #[inline]
    pub(super) fn forget_host_calls(&mut self) {
        if !self.host_calls.is_empty() {
            self.host_calls.clear();
        }
        self.calls_made = 0;
    }

    /// The lowest guess that waits for `id`, directly or not.
    fn guess_after(&self, id: FormulaId) -> Option<usize> {
        let mut lowest = None;
        for (position, entry) in self.stack.iter().enumerate().rev() {
            if entry.is_started && entry.id == id {
                return lowest;
            }
            if entry.is_started && entry.is_guess {
                lowest = Some(position);
            }
        }
        lowest
    }

    /// The formulas without a result that the last run read.
    pub(super) fn take_missing(&mut self) -> FormulaWork {
        std::mem::take(&mut self.missing)
    }

    fn queue_missing(&mut self) {
        let count = self.missing.len();
        for position in (0..count).rev() {
            if let Some(id) = self.missing.id_at(position) {
                self.stack.push(Unfinished {
                    id,
                    is_started: false,
                    is_guess: position > 0,
                    pulled_before: 0,
                    host_calls: Vec::new(),
                });
            }
        }
        self.missing.clear();
    }

    /// Runs `call`, unless an earlier run of the formula made the same call at
    /// this place. A run that already lacks a value asks the host nothing.
    pub(super) fn call_host(
        &mut self,
        name: &str,
        arguments: Vec<CustomArgument>,
        call: impl FnOnce(&[CustomArgument]) -> Value,
    ) -> Value {
        if !self.is_run_complete() {
            return PLACEHOLDER;
        }
        let place = self.calls_made;
        self.calls_made += 1;
        if let Some(earlier) = self.host_calls.get(place) {
            if earlier.name == name && earlier.arguments == arguments {
                return earlier.result.clone();
            }
        }

        let result = call(&arguments);
        self.host_calls.truncate(place);
        self.host_calls.push(HostCall {
            name: name.to_owned(),
            arguments,
            result: result.clone(),
        });
        result
    }
}

impl CellStore {
    /// What the running formula gets for formula `id`, which has no result.
    #[cold]
    #[inline(never)]
    pub(super) fn read_unfinished(
        &self,
        id: FormulaId,
        cell: AbsCellKey,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let results = &mut *pass.results;
        if self.circular.is_iterating()
            && results.pulled(id).is_some()
            && results.unfinished.is_run_complete()
            && !self.join_loop_of(cell, &mut results.unfinished)
        {
            return PLACEHOLDER;
        }
        if let Some(result) = results.pulled(id) {
            if let Value::Error(error) = result {
                super::not_loaded::read_error(*error);
            }

            return result.clone();
        }

        if !results.visiting.contains(id) {
            if results.unfinished.refuted_guess.is_none() {
                results.unfinished.missing.insert(id);
            }
            return PLACEHOLDER;
        }

        if !results.unfinished.is_run_complete() {
            return PLACEHOLDER;
        }

        results.unfinished.refuted_guess = results.unfinished.guess_after(id);
        if results.unfinished.refuted_guess.is_some() {
            return PLACEHOLDER;
        }

        self.back_edge_value(cell)
    }

    /// Puts the reader of `cell`, which has a result, into the loop that `cell`
    /// still waits for. `false` when only a guess leads from the loop to the
    /// reader.
    fn join_loop_of(&self, cell: AbsCellKey, unfinished: &mut UnfinishedFormulas) -> bool {
        if let Some(head) = iteration::open_loop_of(cell) {
            let head_id = self.formula_id(head);
            unfinished.refuted_guess = head_id.and_then(|id| unfinished.guess_after(id));
            if unfinished.refuted_guess.is_some() {
                return false;
            }
            iteration::join_loop_from(head);
        }
        iteration::record_iteration_read(cell);
        true
    }

    /// The result of the started formula `id`, after everything it reads. It is
    /// void when the run refuted a guess that an outer level holds, which only
    /// a loop that iterates while other formulas wait can do.
    #[inline]
    pub(super) fn run_formula(
        &mut self,
        id: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> EvalResult {
        results.unfinished.forget_host_calls();
        loop {
            let result = self.eval_formula_body(id, &mut EvalPass { affected, results });
            if results.unfinished.missing.is_empty() {
                return result;
            }

            self.finish_missing(id, affected, results);
            if results.unfinished.refuted_guess.is_some() {
                return PLACEHOLDER;
            }
        }
    }

    /// Finishes the formulas that the last run of `reader` read without a
    /// result, so that it can run again.
    #[cold]
    #[inline(never)]
    pub(super) fn finish_missing(
        &mut self,
        reader: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        let pulled_before = results.pulled_count();
        let unfinished = &mut results.unfinished;
        let enclosing_floor = std::mem::replace(&mut unfinished.floor, unfinished.stack.len());
        unfinished.stack.push(Unfinished {
            id: reader,
            is_started: true,
            is_guess: false,
            pulled_before,
            host_calls: std::mem::take(&mut unfinished.host_calls),
        });
        unfinished.queue_missing();
        let first_waiting = results.unfinished.floor + 1;
        self.run_waiting(first_waiting, pulled_before, affected, results);

        let unfinished = &mut results.unfinished;
        unfinished.floor = enclosing_floor;
        unfinished.calls_made = 0;
        unfinished.host_calls = unfinished
            .stack
            .pop()
            .map_or_else(Vec::new, |entry| entry.host_calls);
    }

    /// Runs the spill `id`, after everything it turns out to read. No other
    /// formula runs meanwhile.
    #[inline(never)]
    pub(super) fn run_spill(
        &mut self,
        id: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        let pulled_before = results.pulled_count();
        results.unfinished.missing.insert(id);
        results.unfinished.queue_missing();
        self.run_waiting(0, pulled_before, affected, results);
        results.unfinished.forget_host_calls();
        self.flush_pulled(results);
    }

    /// Finishes the formulas on the stack from `first_waiting` up.
    fn run_waiting(
        &mut self,
        first_waiting: usize,
        pulled_before: usize,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        while results.unfinished.stack.len() > first_waiting {
            self.advance_top(affected, results);
            if results.unfinished.refuted_guess.is_some() {
                self.drop_from(first_waiting, pulled_before, results);
            }
        }
    }

    /// Runs the top formula once, and finishes it unless it lacks a value.
    fn advance_top(&mut self, affected: &FormulaWork, results: &mut FormulaResults) {
        let pulled_count = results.pulled_count();
        let Some(top) = results.unfinished.stack.last_mut() else {
            return;
        };
        let id = top.id;
        if !top.is_started {
            top.pulled_before = pulled_count;
        }
        results.unfinished.calls_made = 0;
        results.unfinished.host_calls = std::mem::take(&mut top.host_calls);
        if !std::mem::replace(&mut top.is_started, true) {
            if results.has(id) {
                results.unfinished.stack.pop();
                return;
            }
            self.start_formula(id, results);
        }

        let run = match self.pending_anchor(id, results) {
            Some(anchor) => Run::Spill(anchor, self.run_anchor(anchor, affected, results)),
            None => Run::Value(self.eval_formula_body(id, &mut EvalPass { affected, results })),
        };
        let unfinished = &mut results.unfinished;
        if let Some(top) = unfinished.stack.last_mut() {
            top.host_calls = std::mem::take(&mut unfinished.host_calls);
        }
        if unfinished.is_run_complete() {
            unfinished.stack.pop();
            match run {
                Run::Spill(anchor, array) => self.finish_spill(anchor, array, affected, results),
                Run::Value(value) => self.finish_formula(id, value, affected, results),
            }
        }

        let unfinished = &mut results.unfinished;
        match unfinished.refuted_guess {
            // The formula below runs without the guess, and asks again if it
            // does read it.
            Some(guess) if guess > unfinished.floor => {
                unfinished.refuted_guess = None;
                let pulled_before = unfinished.stack[guess].pulled_before;
                self.drop_from(guess, pulled_before, results);
            }
            Some(_) => {}
            None => unfinished.queue_missing(),
        }
    }

    /// Takes the formulas from `position` up off the stack, as if they had not
    /// started. Of the results after the first `pulled_before`, those that still
    /// wait for a loop go too.
    fn drop_from(&self, position: usize, pulled_before: usize, results: &mut FormulaResults) {
        for id in results.pulled_since(pulled_before) {
            let cell = self.formula_slots.location(id);
            if cell.is_some_and(iteration::leave_pending_loop) {
                results.unsettle(id);
            }
        }
        let dropped = results.unfinished.stack.drain(position..);
        for entry in dropped.filter(|entry| entry.is_started) {
            results.visiting.remove(entry.id);
            if self.circular.is_iterating() {
                iteration::leave_runtime_formula();
            }
        }
    }

    pub(super) fn start_formula(&self, id: FormulaId, results: &mut FormulaResults) {
        results.visiting.insert(id);
        if self.circular.is_iterating() {
            if let Some(cell) = self.formula_slots.location(id) {
                iteration::enter_runtime_formula(cell);
            }
        }
    }

    pub(super) fn finish_formula(
        &mut self,
        id: FormulaId,
        result: EvalResult,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        results.visiting.remove(id);
        if !self.circular.is_iterating() {
            self.settle_result(id, result, results);
            return;
        }

        // A loop found here can still change it.
        results.pull(id, result);
        let settled = self
            .formula_slots
            .location(id)
            .and_then(|cell| self.finish_runtime_formula(cell, affected, results));
        if let Some(value) = settled {
            results.pull(id, value);
        }
    }
}
