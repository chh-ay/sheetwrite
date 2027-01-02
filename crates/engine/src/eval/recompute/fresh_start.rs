//! Calculates a circle through a spill from the sheet alone.
//!
//! What a pass finds from before it can be part of such a circle: a result that the pass
//! will still change, the cells of an old spill, or a loop that was known. A new sheet
//! with the same contents has none of it. So once a spill leads back to itself, the
//! formulas of the pass and all that they reach lose what is left over, and run as in a
//! new sheet.
//!
//! A spill outside that wants cells which one of them had filled isn't part of it. It is
//! asked again once that one has its result.
//!
//! **Why this ends.** They start again only when a formula that joined during the run
//! leads back to them, and the step that finds this adds it to the set. No formula
//! leaves the set, so each start has at least one more than the last. A spill that is
//! asked again runs within the run, before that is decided. [`super::waits`] says why
//! each run ends, and its counts start anew with it.

use super::spill_order::spill_cells;
use crate::eval::*;
use crate::formula_slots::FormulaMap;
use crate::sorting::sort_by_key96;

impl CellStore {
    /// Runs the spills of the pass.
    pub(super) fn calculate_spills(
        &mut self,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        // A loop that iterates goes on counting from what it shows, so there a loop
        // through a spill does depend on what was before. Without an edit, loops keep
        // the values that they have.
        if self.circular.is_iterating() || self.circular.keeps_values() {
            self.join_what_may_lead_back(affected, results);
            self.run_spills(affected, results);
            return;
        }

        let mut is_fresh = false;
        #[cfg(test)]
        {
            is_fresh |= LOOP_TRIAL.get() == LoopTrial::AlwaysFresh;
        }
        loop {
            if is_fresh {
                self.forget_earlier(affected, results);
            }
            let known = affected.len();
            self.run_spills(affected, results);
            let starts_again = if is_fresh {
                self.joined_the_circle(known, affected, results)
            } else {
                // A circle that this run found can rest on cells that a spill held before,
                // also if the spill gives a single value now.
                results.spill_pass().waits.has_spill_loop
                    || self.has_spill_circle(affected, results)
            };
            if !starts_again {
                return;
            }
            is_fresh = true;
        }
    }

    /// Adds the formulas outside the pass that read a cell of its spills, and what rests
    /// on them, if a spill of the pass may be among that. They can close a loop although
    /// no cell changes, because a formula of the pass can read other cells than before, as
    /// IF does. A loop that iterates has to have them from its first round on, and before
    /// it, nobody knows where OFFSET and INDIRECT lead.
    fn join_what_may_lead_back(&self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        let mut of_pass = self.spills_of(affected);
        if !self.has_dependent_spill(&mut of_pass) {
            return;
        }
        let mut spills = FormulaWork::default();
        spills.extend(affected.ids().filter(|&id| of_pass.ids.contains(id)));

        let mut outside = self.readers_outside(&spills, affected, results.spill_pass());
        if outside.is_empty() {
            return;
        }
        let chooses_reads = |id: &FormulaId| {
            let formula = self.formula_slots.get(*id);
            formula.is_some_and(FormulaEntry::reads_at_runtime)
        };
        outside.extend(affected.ids().filter(chooses_reads));
        let spill_pass = results.spill_pass();
        let mut reached_by = |id: FormulaId| self.readers_within_reach(id, spill_pass);
        let joined = self.leads_to_a_spill(outside, &spills, &mut reached_by);
        affected.extend(joined.iter().flat_map(FormulaWork::ids));
    }

    /// The formulas outside the pass `affected` that read a cell which one of `spills`
    /// fills or wants.
    fn readers_outside(
        &self,
        spills: &FormulaWork,
        affected: &FormulaWork,
        spill_pass: &mut SpillPass,
    ) -> FormulaWork {
        let mut outside = FormulaWork::default();
        for id in spills.ids() {
            let readers = self.readers_of_areas(id, spill_pass).into_iter();
            outside.extend(readers.filter(|&reader| !affected.contains(reader)));
        }
        outside
    }

    fn leads_to_a_spill(
        &self,
        first: FormulaWork,
        spills: &FormulaWork,
        choosers_of: &mut dyn FnMut(FormulaId) -> Vec<FormulaId>,
    ) -> Option<FormulaWork> {
        let (sheets, slots) = (&self.sheets, &self.formula_slots);
        let index = self.graph.index()?;
        what_leads_to_a_spill(sheets, slots, index, first, spills, choosers_of)
    }

    /// Takes everything from the formulas of the pass, and from all that they reach, that
    /// an earlier pass or run left.
    #[cold]
    #[inline(never)]
    fn forget_earlier(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        #[cfg(test)]
        if LOOP_TRIAL.get() == LoopTrial::Wider {
            let all = self.formula_slots.occupied();
            let more = all.filter(|(_, key)| (key.row + key.column).is_multiple_of(2));
            affected.extend(more.map(|(id, _)| id));
        }
        self.select_readers(0, affected);
        let mut place = 0;
        while let Some(id) = affected.id_at(place) {
            place += 1;
            affected.extend(self.readers_of_areas(id, results.spill_pass()));
            if let Some(known) = self.circular.take_spill_loop_of(id) {
                let live = |id: &FormulaId| self.formula_slots.get(*id).is_some();
                let selected = affected.len();
                affected.extend(known.formulas.into_iter().filter(live));
                self.select_readers(selected, affected);
            }
        }

        // An edit selects the edited formulas first, a new sheet those typed first.
        let mut by_cell: Vec<FormulaId> = affected.ids().collect();
        sort_by_key96(&mut by_cell, |&id| self.key_of(id));
        affected.clear();
        for id in by_cell {
            affected.insert(id);
            self.empty_spill(id, results.spill_pass());
            results.unsettle(id);
        }
        let spill_pass = results.spill_pass();
        spill_pass.start_again();
        spill_pass.again.retain(|&(id, _)| !affected.contains(id));
        results.unfinished = UnfinishedFormulas::default();
    }

    /// Whether what joined the pass after its first `known` formulas leads back to one of
    /// these. Then it is part of the circle, and all of them have to start again. What
    /// only reads the circle runs after it as in any pass.
    fn joined_the_circle(
        &self,
        known: usize,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let mut started = FormulaWork::default();
        started.extend(affected.ids().take(known));
        let mut reached = FormulaWork::default();
        reached.extend(affected.ids());
        self.select_readers_of_areas(&mut reached, results);

        let leads_back = reached.ids().skip(known).any(|id| {
            let readers = self.readers_of_areas(id, results.spill_pass());
            readers.iter().any(|&reader| started.contains(reader))
        });
        if leads_back {
            affected.extend(reached.ids());
        }
        leads_back
    }

    /// Selects what reads a cell that a formula of the pass fills or wants: a spill in
    /// a circle doesn't get to fill its cells, and its readers belong to the circle.
    fn select_readers_of_areas(&self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        let mut place = 0;
        while let Some(id) = affected.id_at(place) {
            place += 1;
            affected.extend(self.readers_of_areas(id, results.spill_pass()));
        }
    }

    /// What reads `id`, or a cell that its spill fills, wants, or could fill.
    fn readers_of_areas(&self, id: FormulaId, spill_pass: &mut SpillPass) -> Vec<FormulaId> {
        let own = self.formula_slots.location(id);
        let attempt = own.and_then(|key| {
            let range = self.sheets[key.sheet].spill.attempt(key.local())?;
            Some(spill_cells(key.sheet, range))
        });
        let areas = [
            own.map(CellRange::of_cell),
            attempt,
            spill_pass.waits.wanted(id),
            self.fillable_cells(id),
            self.reachable_cells(id, &mut spill_pass.spills),
        ];
        let mut different: Vec<CellRange> = Vec::new();
        for area in areas.into_iter().flatten() {
            if !different.contains(&area) {
                different.push(area);
            }
        }
        self.readers_of(&different, spill_pass)
    }

    /// What reads a cell that the spill `id` could fill, as [`Self::reachable_cells`].
    fn readers_within_reach(&self, id: FormulaId, spill_pass: &mut SpillPass) -> Vec<FormulaId> {
        let reach = self.reachable_cells(id, &mut spill_pass.spills);
        self.readers_of(reach.as_slice(), spill_pass)
    }

    /// Whether the cells that a spill fills or wants lead back to it, by what the
    /// formulas name and what OFFSET and INDIRECT chose. Also if they only lead to it
    /// from a circle beside it: then the formulas start again without need, which never
    /// shows.
    ///
    /// A formula outside the pass can be part of it: nothing tells it to run if the cells
    /// that it reads stay the same, and a formula of the pass can read others than before.
    ///
    /// Counts the connections only if a spill leads to one, and keeps none: running sums
    /// have as many as the square of their number.
    fn has_spill_circle(&self, affected: &FormulaWork, results: &mut FormulaResults) -> bool {
        let spill_pass = results.spill_pass();
        if !self.has_dependent_spill(&mut spill_pass.spills) {
            return false;
        }
        let mut reached = FormulaWork::default();
        let of_pass = affected.ids();
        reached.extend(of_pass.filter(|&id| spill_pass.spills.ids.contains(id)));

        let mut first = FormulaWork::default();
        for id in reached.ids() {
            first.extend(self.readers_of_areas(id, spill_pass));
        }
        let outside = self.readers_outside(&reached, affected, spill_pass);
        let mut choosers_of = |id: FormulaId| {
            let own = self.formula_slots.location(id).map(CellRange::of_cell);
            let area = self.held_cells(id).or(own);
            let mut readers = spill_pass.choosers_of(area.as_slice());
            readers.extend(self.readers_within_reach(id, spill_pass));
            readers
        };
        if self
            .leads_to_a_spill(first, &reached, &mut choosers_of)
            .is_none()
        {
            return false;
        }
        let takes_outside = !outside.is_empty()
            && self
                .leads_to_a_spill(outside, &reached, &mut choosers_of)
                .is_some();

        let spills: Vec<FormulaId> = reached.ids().collect();
        let mut readers_in_pass = |id: FormulaId| {
            let mut readers = self.readers_of_areas(id, spill_pass);
            readers.retain(|&reader| takes_outside || affected.contains(reader));
            readers
        };

        let mut leading_to: FormulaMap<usize> = FormulaMap::default();
        let mut place = 0;
        while let Some(id) = reached.id_at(place) {
            place += 1;
            let readers = readers_in_pass(id);
            for &reader in &readers {
                *leading_to.get_or_insert(reader, 0) += 1;
            }
            reached.extend(readers);
        }

        let is_led_to = |id: &FormulaId, leading_to: &FormulaMap<usize>| {
            leading_to.get(*id).is_some_and(|&count| count > 0)
        };
        if !spills.iter().any(|id| is_led_to(id, &leading_to)) {
            return false;
        }

        // Without those that nothing leads to, only circles are left and what they lead to.
        let all = reached.ids();
        let mut free: Vec<FormulaId> = all.filter(|id| !is_led_to(id, &leading_to)).collect();
        while let Some(id) = free.pop() {
            let readers = readers_in_pass(id).into_iter();
            free.extend(readers.filter(|&reader| {
                let count = leading_to.get_or_insert(reader, 0);
                *count -= 1;
                *count == 0
            }));
        }
        spills.iter().any(|id| is_led_to(id, &leading_to))
    }
}
