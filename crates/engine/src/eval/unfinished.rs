//! Formulas put aside because they read a formula without a result, which
//! OFFSET, INDIRECT and a spill's formula can.
//!
//! A formula never calculates another one, so a chain needs no call stack. The
//! run goes on with a placeholder, to meet everything else that is missing, and
//! its result is thrown away. The missing formulas run from a list, and then
//! the formula runs again.

mod sweep;

use rustc_hash::FxHashSet;

use super::custom::CustomArgument;
use super::recompute::{PendingAnchor, SpillResult};
use super::{
    cached_formula_value, formula_error_with_entry, literal_cell_value, not_loaded, EvalPass,
    FormulaError, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
};
use crate::convert::usize_from_u64;
use crate::formula_slots::{FormulaId, FormulaMap, FormulaResults, FormulaWork};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{cell_key, AbsCellKey, CellRange, EvalResult, Value};

const PLACEHOLDER: EvalResult = Value::Number(0.0);

/// What the formulas of a loop read of each other at first.
#[derive(Clone, Copy)]
pub(super) enum LoopStart {
    /// Formulas read as 0, and the cells of spills as empty.
    Empty,
    /// What they showed before the pass. Excel iterates on from there.
    Shown,
}

/// What a formula may turn out not to need.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Guess {
    /// A cell that the formula at the place `by` read after a placeholder. That one asks
    /// again after each run, so a guess that fails costs time and never a value.
    Cell { by: usize },
    /// A spill that could fill a cell which the formula reads. Only tried when the
    /// formula starts.
    Spill,
}

struct Unfinished {
    id: FormulaId,
    /// Runs again once the formulas above it are finished.
    is_started: bool,
    guess: Option<Guess>,
    /// What led back to an earlier formula on a guess of this one. Until this one has
    /// its result, it makes none of these guesses again, and one that needs such a
    /// formula fails at once. Otherwise a total over a loop would run all the other
    /// formulas of the loop again for each of them.
    led_back: FxHashSet<FormulaId>,
    /// The place of the nearest started guess below this entry.
    guess_below: Option<usize>,
    /// The place from which on everything up to this entry is in the open loop.
    loop_from: Option<usize>,
    /// How many results waited to be written when it started.
    pulled_before: usize,
    host_calls: Vec<HostCall>,
    /// Set when this isn't a formula, but a loop that is swept. `id` is its first member.
    sweep: Option<Box<sweep::Sweep>>,
}

impl Unfinished {
    fn formulas(&self) -> Vec<FormulaId> {
        self.sweep
            .as_ref()
            .map_or_else(|| vec![self.id], |sweep| sweep.members().to_vec())
    }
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
    /// Where each formula started on the stack. Only [`Self::place_of`] reads it, because
    /// a formula that has left keeps its last place here.
    places: FormulaMap<usize>,
    /// Where each formula was last put on the stack. [`Self::runs_in_open_loop`] checks
    /// that it still waits there.
    queued: FormulaMap<usize>,
    /// The lowest entry that the running level may drop. Those below belong to
    /// outer levels, and to the formula that [`CellStore::finish_missing`] runs for.
    floor: usize,
    missing: FormulaWork,
    /// The unfinished spill that filled a cell which the running formula read.
    missing_filler: Option<FormulaId>,
    /// The cells that spills changed too late for an earlier run of the running
    /// formula, and those of these spills that this run read.
    watched: Vec<(CellRange, FormulaId)>,
    /// The cells of `watched` that are covered now, each with its value.
    covered: Vec<CoveredCell>,
    read_spills: Vec<FormulaId>,
    /// The guess on the stack without which the running formula would not read
    /// a formula that waits for it. It stays set until [`CellStore::advance_top`]
    /// of the level that holds the guess has dropped it.
    refuted_guess: Option<usize>,
    /// The formulas whose guess was wrong since the last one got a result. Each reader
    /// would try them again, and each of them its own guesses. What an entry remembers in
    /// `led_back` goes with it, so only this keeps guesses within guesses from starting
    /// over without end.
    failed_guesses: FormulaWork,
    /// Where the loop starts on the stack that the running formula closes through
    /// the cells of a spill.
    spill_loop: Option<usize>,
    /// The formulas found so far of the loop that is swept once its lowest one on the
    /// stack ends.
    open_loop: FxHashSet<FormulaId>,
    /// The place of the sweep that each formula is a member of.
    swept: FormulaMap<Option<usize>>,
    /// Formulas that joined the topmost sweep since its last member ran.
    joining: Vec<FormulaId>,
    /// Set while a run only finds out what the formula reads without a result.
    search: Option<LoopStart>,
    /// Whether the running formula read one that shows a loop, so it shows it too.
    pub(super) met_loop: bool,
    /// The calls to an app's own functions that the running formula made, in this run
    /// and the ones before it, and how many of these calls this run has made.
    host_calls: Vec<HostCall>,
    calls_made: usize,
}

/// A cell that a watched run may only read through [`CellStore::eval_at`], with the
/// value that a spill had put there.
pub(super) type CoveredCell = (AbsCellKey, Option<(u8, u64)>);

impl EvalPass<'_> {
    /// The value of a cell without a source, `filled` as its storage tells it. Empty
    /// without one.
    #[inline]
    pub(super) fn spilled_value(&self, filled: Option<(u8, u64)>) -> (u8, u64) {
        let value = match filled {
            Some((KIND_FORMULA, place)) => self.covered_value(place),
            shown => shown,
        };
        value.unwrap_or((KIND_EMPTY, 0))
    }

    #[cold]
    #[inline(never)]
    fn covered_value(&self, place: u64) -> Option<(u8, u64)> {
        let covered = &self.results.unfinished.covered;
        let covered_cell = covered.get(usize_from_u64(place));
        covered_cell.and_then(|&(_, value)| value)
    }
}

impl UnfinishedFormulas {
    /// Whether the running formula has read nothing without a result.
    #[inline]
    pub(super) const fn is_run_complete(&self) -> bool {
        self.missing.is_empty()
            && self.search.is_none()
            && self.missing_filler.is_none()
            && self.refuted_guess.is_none()
            && self.spill_loop.is_none()
    }

    pub(super) const fn start_search(&mut self, start: LoopStart) {
        self.search = Some(start);
    }

    pub(super) const fn is_search(&self) -> bool {
        self.search.is_some()
    }

    /// Whether the running formula records its reads of a cell in `range`.
    #[inline]
    pub(crate) fn watches(&self, range: CellRange) -> bool {
        self.watched.iter().any(|(area, _)| area.meets(range))
    }

    #[inline]
    pub(super) const fn is_watched(&self) -> bool {
        !self.watched.is_empty()
    }

    pub(super) fn start_watching(
        &mut self,
        areas: Vec<(CellRange, FormulaId)>,
        covered: Vec<CoveredCell>,
    ) {
        self.watched = areas;
        self.covered = covered;
        self.read_spills.clear();
    }

    pub(super) fn take_covered(&mut self) -> Vec<CoveredCell> {
        std::mem::take(&mut self.covered)
    }

    /// The spills whose changed cells the watched run read.
    pub(super) fn end_watching(&mut self) -> Vec<FormulaId> {
        self.watched.clear();
        std::mem::take(&mut self.read_spills)
    }

    /// Records a read of `cell` in a watched run.
    #[inline(never)]
    pub(super) fn note_watched_read(&mut self, cell: AbsCellKey) {
        let read = self.watched.iter().filter(|(area, _)| area.contains(cell));
        self.read_spills.extend(read.map(|&(_, spill)| spill));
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
        let place = self.place_of(id);
        let is_above = |guess: &usize| place.is_none_or(|own| *guess > own);
        let next = |&guess: &usize| self.stack[guess].guess_below.filter(is_above);
        std::iter::successors(self.guess_under(self.stack.len()).filter(is_above), next).last()
    }

    /// The place on the stack where `id` has started and waits.
    fn place_of(&self, id: FormulaId) -> Option<usize> {
        let place = *self.places.get(id)?;
        let entry = self.stack.get(place)?;
        (entry.is_started && entry.id == id && entry.sweep.is_none()).then_some(place)
    }

    /// The place of the nearest started guess below `place`.
    fn guess_under(&self, place: usize) -> Option<usize> {
        let below = place.checked_sub(1)?;
        let entry = &self.stack[below];
        if entry.is_started && entry.guess.is_some() {
            Some(below)
        } else {
            entry.guess_below
        }
    }

    /// Marks the topmost entry as started.
    fn start_top(&mut self) {
        let Some(place) = self.stack.len().checked_sub(1) else {
            return;
        };
        let top = &mut self.stack[place];
        top.is_started = true;
        *self.places.get_or_insert(top.id, place) = place;
    }

    fn push(&mut self, id: FormulaId, guess: Option<Guess>) {
        if guess.is_some() && self.failed_guesses.contains(id) {
            return;
        }
        let place = self.stack.len();
        *self.queued.get_or_insert(id, place) = place;
        self.stack.push(Unfinished {
            id,
            is_started: false,
            guess,
            led_back: FxHashSet::default(),
            guess_below: self.guess_under(self.stack.len()),
            loop_from: None,
            pulled_before: 0,
            host_calls: Vec::new(),
            sweep: None,
        });
    }

    /// Whether `id` already waits on the stack within the loop that the running formula
    /// is in. Then it runs before the loop is swept, and the running one again with it.
    /// Queued by every member, the formulas of one range would be there as often as the
    /// square of their number.
    fn runs_in_open_loop(&self, id: FormulaId) -> bool {
        let Some(start) = self.stack.last().and_then(|top| top.loop_from) else {
            return false;
        };
        self.queued.get(id).is_some_and(|&place| {
            let waiting = self.stack.get(place);
            place > start && waiting.is_some_and(|entry| entry.id == id && !entry.is_started)
        })
    }

    /// The formulas without a result that the last run read.
    pub(super) fn take_missing(&mut self) -> FormulaWork {
        std::mem::take(&mut self.missing)
    }

    fn queue_missing(&mut self) {
        let reader = self.stack.len().checked_sub(1);
        for position in (0..self.missing.len()).rev() {
            let Some(id) = self.missing.id_at(position) else {
                continue;
            };
            let guesser = reader.filter(|_| position > 0);
            if guesser.is_some_and(|by| self.stack[by].led_back.contains(&id)) {
                continue;
            }
            self.push(id, guesser.map(|by| Guess::Cell { by }));
        }
        self.missing.clear();
        if let Some(spill) = self.missing_filler.take() {
            self.push(spill, None);
        }
    }

    /// The guess that surely needs a formula which led back from its guesser before.
    fn failing_guess(&self) -> Option<usize> {
        let needed = self.missing.id_at(0)?;
        let guess = self.guess_under(self.stack.len())?;
        let Some(Guess::Cell { by }) = self.stack[guess].guess else {
            return None;
        };
        self.stack[by].led_back.contains(&needed).then_some(guess)
    }

    /// Has the formula that made the guess at `place` remember what led back on it.
    fn note_led_back(&mut self, place: usize) {
        if let Some(Guess::Cell { by }) = self.stack[place].guess {
            let (below, above) = self.stack.split_at_mut(place);
            let started = above.iter().filter(|entry| entry.is_started);
            below[by].led_back.extend(started.map(|entry| entry.id));
        }
    }

    /// Runs `call`, unless an earlier run of the formula made the same call at
    /// this place. A run that already lacks a value calls none of the app's functions.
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

impl FormulaResults {
    /// What a formula gets that reads a cell of a settled loop: it shows the loop too.
    /// While spills run, it goes on with 0 to find what else it reads. Otherwise which
    /// of two loops ended first would decide whether the other one is found.
    #[cold]
    const fn loop_value(&mut self) -> EvalResult {
        if self.unfinished.is_search() {
            return PLACEHOLDER;
        }
        self.unfinished.met_loop = true;
        if self.spill_pass.is_some() {
            return PLACEHOLDER;
        }
        Value::Error(FormulaError::Circular)
    }

    /// Whether `id` can run before a loop that reads it ends: it doesn't wait for the
    /// loop, or only on a guess.
    pub(super) fn can_go_first(&self, id: FormulaId) -> bool {
        !self.visiting.contains(id) || self.unfinished.guess_after(id).is_some()
    }

    /// Has `formulas` run before what is on the stack, and then `head`, which closes the
    /// loop again that they are beside. One that is on the stack already waits on a
    /// guess, which is dropped.
    pub(super) fn run_first(&mut self, head: FormulaId, formulas: Vec<FormulaId>) {
        self.unfinished.push(head, None);
        for id in formulas {
            if self.visiting.contains(id) {
                let guess = self.unfinished.guess_after(id);
                let known = self.unfinished.refuted_guess;
                self.unfinished.refuted_guess = known.into_iter().chain(guess).min();
            } else {
                self.unfinished.push(id, None);
            }
        }
    }
}

impl CellStore {
    /// The unfinished spill that filled the cell.
    #[inline]
    pub(super) fn open_filler(
        data: &SheetData,
        row: usize,
        column: usize,
        pass: &EvalPass<'_>,
    ) -> Option<FormulaId> {
        pass.results.spill_pass.as_ref()?;
        let owner = data.spill.owner(cell_key(row, column)?)?;
        let filler = data.formulas.id(owner)?;
        let is_open = pass.affected.contains(filler) && !pass.results.has(filler);
        is_open.then_some(filler)
    }

    /// Whether an unfinished spill filled the cell, so the running formula has to
    /// wait for it.
    #[inline]
    pub(super) fn waits_for_filler(
        &self,
        sheet: SheetHandle,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> bool {
        pass.results.spill_pass.is_some() && self.wait_for_filler(sheet, row, column, pass)
    }

    #[inline(never)]
    fn wait_for_filler(
        &self,
        sheet: SheetHandle,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> bool {
        let Some(local) = cell_key(row, column) else {
            return false;
        };
        let cell = AbsCellKey::from_local(sheet, local);
        let filler = Self::open_filler(&self.sheets[sheet], row, column, pass);
        let results = &mut *pass.results;
        let watched = results.unfinished.watched.iter();
        let late = watched.filter(|&&(area, spill)| {
            area.contains(cell) && pass.affected.contains(spill) && !results.has(spill)
        });
        let mut open = filler.into_iter().chain(late.map(|&(_, spill)| spill));
        let first = open.next();
        // Only a search asks for all that can fill the cell.
        let others: Vec<FormulaId> = if results.unfinished.is_search() {
            open.collect()
        } else {
            Vec::new()
        };

        let unfinished = &mut results.unfinished;
        if unfinished.is_watched() {
            unfinished.note_watched_read(cell);
        }
        let Some(spill) = first else {
            return false;
        };

        if unfinished.is_search() {
            unfinished.missing.insert(spill);
            unfinished.missing.extend(others);
            return true;
        }
        // A spill gives up its old cells itself when it reads them.
        if unfinished
            .stack
            .last()
            .is_none_or(|entry| entry.id == spill)
        {
            return false;
        }
        if !unfinished.is_run_complete() {
            return true;
        }

        if self.is_swept(spill, results) {
            // It still fills the cells of its last sweep.
            results.unfinished.join_sweep_of(spill);
            return false;
        }

        if !results.visiting.contains(spill) {
            results.unfinished.missing_filler = Some(spill);
            return true;
        }
        if !self.meets_waiting(spill, results) {
            results.unfinished.met_loop = true;
        }
        true
    }
}

impl CellStore {
    /// [`Self::eval_at`] for a cell that holds a formula. Apart, so that the read
    /// of a plain value stays short.
    #[inline(never)]
    pub(super) fn formula_cell_value(
        &self,
        sheet: SheetHandle,
        row: usize,
        column: usize,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let data = &self.sheets[sheet];
        let i = data.cells.index(row, column);
        // A `KIND_FORMULA` cell without a formula entry keeps its last number.
        let Some(key) = cell_key(row, column) else {
            return Value::number(data.cells.num_at(i));
        };
        let Some(id) = data.formulas.id(key) else {
            return match data.cells.calculated_error_at(i) {
                Some(error) => Value::Error(error),
                None => Value::number(data.cells.num_at(i)),
            };
        };
        if !pass.affected.contains(id) {
            let error = formula_error_with_entry(data, key, self.formula_slots.get(id));
            if let Some(shown) = error {
                not_loaded::read_error(shown);
            }

            let value = cached_formula_value(data, &self.strings, i, error);
            if value == Value::Error(FormulaError::Circular) {
                return pass.results.loop_value();
            }
            return value;
        }

        if pass.results.unfinished.is_watched() {
            let cell = AbsCellKey::from_local(sheet, key);
            pass.results.unfinished.note_watched_read(cell);
        }
        // A formula this pass settled has its result in its cell already;
        // iteration still records the read.
        if !pass.results.is_settled(id) {
            return self.read_unfinished(id, AbsCellKey::from_local(sheet, key), pass);
        }
        if self.circular.keeps_values() && self.circular.formulas().contains(id) {
            pass.results.unfinished.met_loop = true;
        }
        if self.is_sweeping(pass.results)
            && pass.results.unfinished.is_run_complete()
            && !pass.results.unfinished.join_sweep_of(id)
        {
            return PLACEHOLDER;
        }
        // This pass wrote the whole result, errors included, to the
        // calculated slot, so no source-error lookup is needed.
        let Some((kind, payload)) = data.cells.calculated_cell_at(i) else {
            return Value::number(data.cells.num_at(i));
        };
        if kind == KIND_ERROR {
            let error = FormulaError::from_calculated_or_value_error(payload);
            if error == FormulaError::Circular {
                return pass.results.loop_value();
            }
            not_loaded::read_error(error);
        }

        literal_cell_value(&self.strings, kind, payload)
    }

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
        if let Some(start) = results.unfinished.search {
            results.unfinished.missing.insert(id);
            return match start {
                LoopStart::Empty => PLACEHOLDER,
                LoopStart::Shown => self.shown_before(id, results),
            };
        }
        if self.circular.is_iterating()
            && results.pulled(id).is_some()
            && results.unfinished.is_run_complete()
            && !results.unfinished.join_loop_of(id)
        {
            return PLACEHOLDER;
        }
        if let Some(result) = results.pulled(id) {
            if let Value::Error(error) = result {
                not_loaded::read_error(*error);
            }

            return result.clone();
        }

        if !results.visiting.contains(id) {
            if results.unfinished.runs_in_open_loop(id) {
                return self.starting_value(cell);
            }
            if results.unfinished.refuted_guess.is_none() {
                results.unfinished.missing.insert(id);
            }
            return PLACEHOLDER;
        }

        if !results.unfinished.is_run_complete() {
            return PLACEHOLDER;
        }

        if self.meets_waiting(id, results) {
            return PLACEHOLDER;
        }
        if self.is_swept(id, results) || results.unfinished.is_member(id) {
            results.unfinished.join_sweep_of(id);
            return self.starting_value(cell);
        }

        results.unfinished.met_loop = true;
        if self.circular.is_iterating() {
            if let Some(place) = results.unfinished.place_of(id) {
                results.unfinished.open_loop_from(place);
            }
            return self.starting_value(cell);
        }
        Value::Error(FormulaError::Circular)
    }

    /// Records why the running formula can't get the result of `id`, which waits for
    /// it: a guess was wrong, or they are a loop through a spill. `false` for a loop
    /// of written references.
    fn meets_waiting(&self, id: FormulaId, results: &mut FormulaResults) -> bool {
        results.unfinished.refuted_guess = results.unfinished.guess_after(id);
        if results.unfinished.refuted_guess.is_none() {
            results.unfinished.spill_loop = self.spill_loop_from(id, results);
        }
        !results.unfinished.is_run_complete()
    }

    /// Whether loops are swept: all with iteration, and else a ring through sizes while it
    /// is tried whether it comes to rest.
    fn is_sweeping(&self, results: &FormulaResults) -> bool {
        let spill_pass = results.spill_pass.as_deref();
        self.circular.is_iterating() || spill_pass.is_some_and(|known| known.waits.swept.is_some())
    }

    /// Whether the running formula `id` is a member of a loop that is being swept.
    /// Its readers get the value of its last sweep. Taken for a new loop, it would
    /// start the sweeps again within each one.
    fn is_swept(&self, id: FormulaId, results: &FormulaResults) -> bool {
        self.is_sweeping(results)
            && results.visiting.contains(id)
            && results
                .spill_pass
                .as_deref()
                .is_some_and(|spill_pass| spill_pass.waits.is_fixed(id))
    }

    /// Where the loop starts on the stack that the running formula closes by
    /// reading `id`, in a pass with spills. While loops iterate, only if a spill is in
    /// it.
    #[inline(never)]
    fn spill_loop_from(&self, id: FormulaId, results: &FormulaResults) -> Option<usize> {
        results.spill_pass.as_deref()?;
        if self.is_swept(id, results) {
            return None;
        }

        let unfinished = &results.unfinished;
        let start = unfinished.place_of(id)?;
        if start < unfinished.floor {
            return None;
        }
        // Without iteration, the search for the members finds a spill beside the chain.
        let mut chain = unfinished.stack[start..].iter();
        let is_through_spill = !self.circular.is_iterating()
            || chain
                .any(|entry| entry.is_started && self.pending_anchor(entry.id, results).is_some());
        is_through_spill.then_some(start)
    }

    /// The result of the started formula `id`, after everything it reads, in a pass
    /// where no loop iterates.
    #[inline]
    pub(super) fn run_formula(
        &mut self,
        id: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> EvalResult {
        results.unfinished.forget_host_calls();
        loop {
            let result = self.eval_formula_body(id, &mut EvalPass { affected, results });
            if results.unfinished.missing.is_empty() && results.unfinished.missing_filler.is_none()
            {
                return result;
            }

            self.finish_missing(id, affected, results);
        }
    }

    /// Finishes the formulas that the last run of `reader` read without a
    /// result, so that it can run again.
    #[cold]
    #[inline(never)]
    pub(super) fn finish_missing(
        &mut self,
        reader: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let pulled_before = results.pulled_count();
        let unfinished = &mut results.unfinished;
        let first_waiting = unfinished.stack.len() + 1;
        let enclosing_floor = std::mem::replace(&mut unfinished.floor, first_waiting);
        unfinished.stack.push(Unfinished {
            id: reader,
            is_started: false,
            guess: None,
            led_back: FxHashSet::default(),
            guess_below: unfinished.guess_under(unfinished.stack.len()),
            loop_from: None,
            pulled_before,
            host_calls: std::mem::take(&mut unfinished.host_calls),
            sweep: None,
        });
        unfinished.start_top();
        unfinished.queue_missing();
        self.run_waiting(first_waiting, pulled_before, affected, results);

        let unfinished = &mut results.unfinished;
        unfinished.floor = enclosing_floor;
        unfinished.calls_made = 0;
        unfinished.host_calls = unfinished
            .stack
            .pop()
            .map_or_else(Vec::new, |entry| entry.host_calls);
    }

    /// Runs `id`, after everything it turns out to read. No other formula runs
    /// meanwhile.
    #[inline(never)]
    pub(super) fn run_on_stack(
        &mut self,
        id: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let pulled_before = results.pulled_count();
        let unfinished = &mut results.unfinished;
        let first_waiting = unfinished.stack.len();
        let enclosing_floor = std::mem::replace(&mut unfinished.floor, first_waiting);
        unfinished.push(id, None);
        self.run_waiting(first_waiting, pulled_before, affected, results);
        results.unfinished.floor = enclosing_floor;
        results.unfinished.forget_host_calls();
        self.flush_pulled(results);
    }

    /// Finishes the formulas on the stack from `first_waiting` up.
    fn run_waiting(
        &mut self,
        first_waiting: usize,
        pulled_before: usize,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        while results.unfinished.stack.len() > first_waiting {
            self.advance_top(affected, results);
            if results.unfinished.refuted_guess.is_some() {
                self.drop_from(first_waiting, pulled_before, affected, results);
            }
        }
    }

    /// Runs the top formula once, and finishes it unless it lacks a value.
    fn advance_top(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        let pulled_count = results.pulled_count();
        let waiting = results.unfinished.stack.last();
        let is_sweep = waiting.is_some_and(|top| top.sweep.is_some());
        if is_sweep {
            self.advance_sweep(affected, results);
            return;
        }
        if waiting.is_some_and(|top| top.is_started && results.is_settled(top.id)) {
            // It waited for a loop that it turned out to be in, and ended with it.
            let place = results.unfinished.stack.len() - 1;
            self.drop_from(place, pulled_count, affected, results);
            return;
        }
        let Some(top) = results.unfinished.stack.last_mut() else {
            return;
        };
        let id = top.id;
        if !top.is_started {
            top.pulled_before = pulled_count;
        }
        results.unfinished.calls_made = 0;
        results.unfinished.host_calls = std::mem::take(&mut top.host_calls);
        if !top.is_started {
            results.unfinished.start_top();
            if results.has(id) {
                results.unfinished.stack.pop();
                return;
            }
            results.visiting.insert(id);
            if self.let_spills_go_first(id, results) {
                self.settle_stack(affected, results);
                return;
            }
        }

        self.watch(id, results);
        let run = match self.pending_anchor(id, results) {
            Some(anchor) => Run::Spill(anchor, self.run_anchor(anchor, affected, results)),
            None => Run::Value(self.eval_formula_body(id, &mut EvalPass { affected, results })),
        };
        self.end_watch(id, results);
        let unfinished = &mut results.unfinished;
        if let Some(top) = unfinished.stack.last_mut() {
            top.host_calls = std::mem::take(&mut unfinished.host_calls);
        }
        if unfinished.is_run_complete() {
            unfinished.failed_guesses.clear();
            unfinished.stack.pop();
            if let Some(spill_pass) = results.spill_pass.as_deref_mut() {
                let is_too_often = spill_pass.waits.count_run(affected.len());
                #[cfg(test)]
                assert!(!is_too_often, "a formula ran again without a new wait");
                debug_assert!(!is_too_often, "a formula ran again without a new wait");
            }
            match run {
                Run::Spill(anchor, array) => {
                    self.finish_spill(anchor, array, affected, results);
                    self.send_readers_back(affected, results);
                }
                Run::Value(value) => self.finish_formula(id, value, results),
            }
        }
        self.settle_stack(affected, results);
    }

    /// Puts the spills on the stack that `id` waits for or lets go first. Whether
    /// there are any, or one waits for `id`.
    fn let_spills_go_first(&self, id: FormulaId, results: &mut FormulaResults) -> bool {
        let before = self.spills_before(id, results);
        let mut known = before.known.iter();
        if let Some(&spill) = known.find(|&&spill| results.visiting.contains(spill)) {
            return self.meets_waiting(spill, results);
        }
        let unfinished = &mut results.unfinished;
        for &spill in before.possible.iter().rev() {
            unfinished.push(spill, Some(Guess::Spill));
        }
        for &spill in before.known.iter().rev() {
            unfinished.push(spill, None);
        }
        !before.known.is_empty() || !before.possible.is_empty()
    }

    /// Ends the loop or drops the guess that the last run found, or puts what it
    /// lacks on the stack.
    fn settle_stack(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        if let Some(start) = results.unfinished.spill_loop.take() {
            let on_loop = results.unfinished.stack[start..].iter();
            let chain: Vec<FormulaId> = on_loop
                .filter(|entry| entry.is_started)
                .flat_map(Unfinished::formulas)
                .collect();
            let pulled_before = results.unfinished.stack[start].pulled_before;
            self.drop_from(start, pulled_before, affected, results);
            // The formula that closed the loop is dropped, so nobody lacks what it did.
            results.unfinished.missing.clear();
            results.unfinished.missing_filler = None;
            // Its sweeps can refute a guess further down.
            self.break_loop(&chain, affected, results);
        }

        let unfinished = &mut results.unfinished;
        if unfinished.refuted_guess.is_none() {
            unfinished.refuted_guess = unfinished.failing_guess();
            if unfinished.refuted_guess.is_some() {
                unfinished.missing.clear();
                unfinished.missing_filler = None;
            }
        }
        match unfinished.refuted_guess {
            // The formula below runs without the guess, and asks again if it
            // does read it.
            Some(guess) if guess >= unfinished.floor => {
                unfinished.refuted_guess = None;
                let Unfinished {
                    id, pulled_before, ..
                } = unfinished.stack[guess];
                unfinished.failed_guesses.insert(id);
                unfinished.note_led_back(guess);
                self.drop_from(guess, pulled_before, affected, results);
            }
            Some(_) => {}
            None => unfinished.queue_missing(),
        }
    }

    /// Takes the lowest of `formulas` that has started off the stack, and all above it.
    /// The formula below asks again for what it still lacks.
    pub(super) fn drop_waiting(
        &self,
        formulas: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let unfinished = &results.unfinished;
        let is_one = |entry: &Unfinished| {
            entry.is_started && entry.formulas().iter().any(|id| formulas.contains(id))
        };
        let of_level = unfinished.stack.iter().skip(unfinished.floor);
        if let Some(at) = of_level.clone().position(is_one) {
            let position = unfinished.floor + at;
            let pulled_before = unfinished.stack[position].pulled_before;
            self.drop_from(position, pulled_before, affected, results);
        }
    }

    /// Takes the formulas from `position` up off the stack, as if they had not
    /// started. Of the results after the first `pulled_before`, those that still
    /// wait for a loop go too.
    fn drop_from(
        &self,
        position: usize,
        pulled_before: usize,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let unfinished = &mut results.unfinished;
        unfinished.refuted_guess = unfinished.refuted_guess.filter(|&guess| guess < position);
        let dropped: Vec<Unfinished> = unfinished.stack.drain(position..).collect();
        for id in results.pulled_since(pulled_before) {
            if results.unfinished.leave_open_loop(id) {
                results.unsettle(id);
            }
        }
        for entry in dropped.into_iter().rev().filter(|entry| entry.is_started) {
            if let Some(sweep) = entry.sweep {
                self.leave_sweep(*sweep, affected, results);
            } else {
                results.visiting.remove(entry.id);
                results.unfinished.leave_loops(entry.id);
            }
        }
    }

    pub(super) fn finish_formula(
        &mut self,
        id: FormulaId,
        result: EvalResult,
        results: &mut FormulaResults,
    ) {
        results.visiting.remove(id);
        if !self.circular.is_iterating() {
            self.settle_result(id, result, results);
            return;
        }

        if results.unfinished.waits_for_sweep(id) {
            // The loop can still change it.
            results.pull(id, result);
            self.sweep_open_loop(id, results);
        } else {
            self.settle_result(id, result, results);
        }
    }
}
