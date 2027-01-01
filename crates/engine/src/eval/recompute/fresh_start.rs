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

        #[cfg(test)]
        let leads_back = leads_back || LOOP_TRIAL.get() == LoopTrial::AlwaysFresh;
        let mut is_fresh = leads_back;
        loop {
            if is_fresh {
                self.forget_earlier(affected, results);
            }
            let known = affected.len();
            self.run_spills(affected, results);
            let is_done = if is_fresh {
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

    /// Takes everything from the formulas of the pass, from all that they reach, and from
    /// the loops that they read, that an earlier pass or run left.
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
        loop {
            while let Some(id) = affected.id_at(place) {
                place += 1;
                if let Some(known) = self.circular.take_spill_loop_of(id) {
                    let live = |id: &FormulaId| self.formula_slots.get(*id).is_some();
                    let selected = affected.len();
                    affected.extend(known.formulas.into_iter().filter(live));
                    self.select_readers(selected, affected);
                }
            }
            self.select_loops_read(affected, results.spill_pass());
            if affected.len() == place {
                break;
            }
            self.select_readers(place, affected);
        }

        for id in affected.ids() {
            self.empty_spill(id, results.spill_pass());
            results.unsettle(id);
        }
        results.spill_pass().start_again();
        results.unfinished = Default::default();
    }

    /// Adds the formulas of known loops that one in `affected` reads. What reads a loop
    /// that is found in this pass goes on to see what else it reads.
    fn select_loops_read(&self, affected: &mut FormulaWork, spill_pass: &mut SpillPass) {
        let known = self.circular.formulas().ids();
        let outside: Vec<FormulaId> = known.filter(|&id| !affected.contains(id)).collect();
        for id in outside {
            let cell = self.formula_slots.location(id);
            let readers = self.readers_of(cell.as_slice(), spill_pass);
            if readers.iter().any(|&reader| affected.contains(reader)) {
                affected.insert(id);
            }
        }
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
            let own = self.formula_slots.location(id);
            let attempt = own.and_then(|key| {
                let range = self.sheets[key.sheet].spill.attempt(key.local())?;
                Some(spill_cells(key.sheet, range))
            });
            let own = own.map(CellRange::of_cell);
            let spill_pass = results.spill_pass();
            let areas = [
                own,
                attempt,
                spill_pass.waits.wanted(id),
                self.fillable_cells(id),
            ];
            let cells = areas.map(|area| cells_in(area.as_slice())).concat();
            let found = self.readers_of(&cells, spill_pass).into_iter();
            readers.push(
                found
                    .filter_map(|reader| nodes.get(reader).copied())
                    .collect(),
            );
        }

        let spills = &results.spill_pass().spills.ids;
        let has_spill = |circle: &Vec<usize>| circle.iter().any(|&node| spills.contains(ids[node]));
        circles(&readers).iter().any(has_spill)
    }
}
