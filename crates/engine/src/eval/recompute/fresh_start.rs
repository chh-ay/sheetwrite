//! Calculates a circle through a spill from the sheet alone.
//!
//! What a pass finds from before it can be part of such a circle: a result that the pass
//! will still change, the cells of an old spill, or a loop that was known. A new sheet
//! with the same contents has none of it. So once a spill leads back to itself, the
//! formulas of the pass and all that they reach lose what is left over, and run as in a
//! new sheet.
//!
//! **Why this ends.** They start again only when the run reached a formula outside. The
//! set never shrinks, so that happens once for each formula at most. [`super::waits`]
//! says why each run ends, and its counts start anew with it.

use super::spill_order::{cells_in, spill_cells};
use crate::eval::loop_members::circles;
use crate::eval::*;
use crate::formula_slots::FormulaMap;
use crate::sorting::sort_by_key96;

impl CellStore {
    /// Runs the spills of the pass. `leads_back` tells that the cells of one may lead
    /// back to it.
    pub(super) fn calculate_spills(
        &mut self,
        leads_back: bool,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        // A loop that iterates goes on counting from what it shows, so there a loop
        // through a spill does depend on what was before. Without an edit, loops keep
        // the values that they have.
        if self.circular.is_iterating() || self.circular.keeps_values() {
            self.run_spills(affected, results);
            return;
        }

        let mut is_fresh = leads_back;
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
            let is_done = if is_fresh {
                self.select_readers_of_areas(affected, results);
                affected.len() == known
            } else {
                !self.has_spill_circle(affected, results)
            };
            if is_done {
                return;
            }
            is_fresh = true;
        }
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
        results.spill_pass().start_again();
        results.unfinished = UnfinishedFormulas::default();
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

    /// What reads `id`, or a cell that its spill fills or wants.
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
        ];
        let cells = areas.map(|area| cells_in(area.as_slice())).concat();
        self.readers_of(&cells, spill_pass)
    }

    /// Whether the cells that a spill fills or wants lead back to it, by what the
    /// formulas name and what OFFSET and INDIRECT chose.
    fn has_spill_circle(&self, affected: &FormulaWork, results: &mut FormulaResults) -> bool {
        let spills = &results.spill_pass().spills.ids;
        if !affected.ids().any(|id| spills.contains(id)) {
            return false;
        }

        let ids: Vec<FormulaId> = affected.ids().collect();
        let mut nodes = FormulaMap::default();
        for (node, &id) in ids.iter().enumerate() {
            nodes.get_or_insert(id, node);
        }
        let mut readers = Vec::with_capacity(ids.len());
        for &id in &ids {
            let found = self.readers_of_areas(id, results.spill_pass()).into_iter();
            let within = found.filter_map(|reader| nodes.get(reader).copied());
            readers.push(within.collect());
        }

        let spills = &results.spill_pass().spills.ids;
        let has_spill = |circle: &Vec<usize>| circle.iter().any(|&node| spills.contains(ids[node]));
        circles(&readers).iter().any(has_spill)
    }
}
