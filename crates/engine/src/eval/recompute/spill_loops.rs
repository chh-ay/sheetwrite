//! Loops that close through the cells of a spill, and what their formulas show.
//!
//! A loop can be left over from an earlier state of the workbook. So its spills
//! start once more from empty cells, which no earlier state can influence. If
//! the loop closes again, it belongs to the sheet. As in Excel, its formulas
//! that don't spill then show 0, and its spills run again with that 0. Spills that
//! form a loop on their own show 0 themselves. That holds until a spill outside
//! the loop changes what one of the formulas read: then all of them run again.

use super::spill_order::{cells_of, PendingAnchor};
use crate::eval::loop_members::OpenReads;
use crate::eval::unfinished::{LoopStart, NeededFirst};
use crate::eval::*;
use crate::store::circular::SpillLoop;
use crate::types::CellKey;

type SpilledValues = (Option<CellRange>, Vec<Value>);

/// A loop that is being ended.
struct OpenLoop {
    formulas: Vec<FormulaId>,
    spills: Vec<FormulaId>,
    /// Whether one of its spills gives an array.
    has_array: bool,
}

impl CellStore {
    /// Has all formulas of a known loop run again when one of them does or is gone, or
    /// when a dirty cell of the `seeds` sheets lies where one of its spills wants to be.
    /// So what they show doesn't depend on what they showed before.
    pub(super) fn select_known_loops(&mut self, seeds: &[SheetHandle], affected: &mut FormulaWork) {
        if self.circular.spill_loops().is_empty() {
            return;
        }
        for known in self.circular.take_spill_loops() {
            let is_met = known.wanted.as_ref().is_none_or(|areas| {
                let mut dirty = areas.iter().filter(|area| seeds.contains(&area.sheet));
                dirty.any(|&area| self.has_dirty_cell(area))
            });
            let live = |id: &FormulaId| self.formula_slots.get(*id).is_some();
            let mut formulas = known.formulas.iter();
            if is_met || formulas.any(|id| affected.contains(*id) || !live(id)) {
                let selected = affected.len();
                affected.extend(known.formulas.into_iter().filter(live));
                self.select_readers(selected, selected, affected);
            } else {
                self.circular.add_spill_loop(known);
            }
        }
    }

    fn has_dirty_cell(&self, area: CellRange) -> bool {
        let is_in = |cell: CellKey| area.contains(AbsCellKey::from_local(area.sheet, cell));
        match self.sheets[area.sheet].formulas.dirty_seeds() {
            DirtySeeds::All => true,
            DirtySeeds::Cells(mut cells) => cells.any(|&cell| is_in(cell)),
            DirtySeeds::Ranges(rects) => rects.iter().any(|rect| {
                rect.intersects(crate::graph::DirtyRect {
                    row_start: area.row_start,
                    col_start: area.col_start,
                    row_end: area.row_end,
                    col_end: area.col_end,
                })
            }),
        }
    }

    /// Whether a dirty cell of the `seeds` sheets holds a formula.
    pub(super) fn has_edited_formula(&self, seeds: &[SheetHandle]) -> bool {
        seeds.iter().any(|&sheet| {
            let formulas = &self.sheets[sheet].formulas;
            match formulas.dirty_seeds() {
                DirtySeeds::All | DirtySeeds::Ranges(_) => true,
                DirtySeeds::Cells(mut cells) => cells.any(|&cell| formulas.id(cell).is_some()),
            }
        })
    }

    /// The cells that the spill `id` fills, its own among them.
    pub(in crate::eval) fn held_cells(&self, id: FormulaId) -> Option<CellRange> {
        let key = self.formula_slots.location(id)?;
        let range = self.sheets[key.sheet].spill.installed(key.local())?;
        Some(super::spill_cells(key.sheet, range))
    }

    /// The cells that show results of `id`: those of its spill, or its own.
    pub(super) fn result_cells(&self, id: FormulaId) -> Option<CellRange> {
        let own = self.formula_slots.location(id).map(CellRange::of_cell);
        self.held_cells(id).or(own)
    }

    /// The formulas of `work` row by row, as Excel sweeps a loop.
    pub(super) fn in_rows(&self, work: &FormulaWork) -> Vec<FormulaId> {
        let mut cells: Vec<AbsCellKey> = work.keys(&self.formula_slots).collect();
        crate::sorting::sort_cells_row_major(&mut cells);
        self.formula_ids(&cells).collect()
    }

    /// Every formula of the pass on the loop that `chain` closes. Written references
    /// only say who can't have a result yet, because it may rest on the loop. The
    /// error lists formulas beside the loop that need their results first: what a
    /// member reads can depend on them.
    fn whole_loop(
        &mut self,
        chain: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Result<Vec<FormulaId>, NeededFirst> {
        let has_array = chain.iter().any(|&id| self.has_array(id, results));
        let start = if self.circular.is_iterating() && !has_array {
            LoopStart::Shown
        } else {
            LoopStart::Empty
        };

        let mut open = FormulaWork::default();
        open.extend(chain.iter().copied());
        for &id in chain {
            open.extend(self.open_readers(id, results));
        }
        // The search finds those that do rest on the loop.
        let mut resting = FormulaWork::default();
        let mut followed = chain.len();
        loop {
            self.follow_open(&mut open, followed, affected, results);
            followed = open.len();
            resting.extend(self.set_aside(&open, start, affected, results));

            let mut sized = self.size_open_spills(start, affected, results);
            sized.retain(|&id| open.contains(id));
            for id in sized {
                open.extend(self.open_readers(id, results));
            }
            if followed == open.len() {
                break;
            }
        }
        let reads = loop {
            let roots: Vec<_> = chain.iter().copied().chain(resting.ids()).collect();
            let reads =
                OpenReads::from_roots(&roots, |id| self.leads_to(id, start, affected, results));
            let apart = reads.apart_from(chain, &resting);
            if apart.is_empty() {
                break reads;
            }
            let mut left = FormulaWork::default();
            left.extend(resting.ids().filter(|&id| !apart.contains(id)));
            resting = left;
            for id in apart.ids() {
                results.settle(id);
            }
        };
        for id in resting.ids() {
            self.take_back(id, affected, results);
        }

        let of_chain = |members: &&Vec<FormulaId>| members.iter().any(|id| chain.contains(id));
        let mut found = FormulaWork::default();
        found.extend(reads.loops().iter().filter(of_chain).flatten().copied());
        if found.is_empty() {
            // It closed only through what its spills held before.
            found.extend(chain.iter().copied());
        }

        // A formula beside the loop has its result before the loop ends. Only once: with
        // the values of its run it can lead to a member, although it did not from empty
        // cells, and then the search takes its result back.
        let mut beside: Vec<_> = reads
            .beside(&found)
            .filter(|&id| matches!(start, LoopStart::Empty) && results.can_go_first(id))
            .collect();
        beside.retain(|&id| results.spill_pass().loops.let_first(id));
        if beside.is_empty() {
            Ok(self.in_rows(&found))
        } else {
            Err(NeededFirst(beside))
        }
    }

    /// Takes back the results of the formulas `open` for a search. Returns those that
    /// had one.
    fn set_aside(
        &self,
        open: &FormulaWork,
        start: LoopStart,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<FormulaId> {
        let mut had_result = Vec::new();
        match start {
            LoopStart::Shown => open.ids().for_each(|id| {
                self.shown_before(id, results);
            }),
            LoopStart::Empty => had_result.extend(
                open.ids()
                    .filter(|&id| results.is_settled(id) || !affected.contains(id)),
            ),
        }
        for &id in &had_result {
            self.join_pass(id, affected, results);
            results.unsettle(id);
        }

        for id in open.ids().filter(|&id| results.has(id)).collect::<Vec<_>>() {
            self.take_back(id, affected, results);
        }
        had_result
    }

    /// Adds to `open` what rests on its formulas from number `from` on.
    fn follow_open(
        &self,
        open: &mut FormulaWork,
        mut from: usize,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        while let Some(id) = open.id_at(from) {
            from += 1;
            // Nothing has a result that rests on a formula that never had one. A spill
            // that hasn't run yet can fill its cells from the last pass, and one that
            // started again filled them before.
            let has_had_one = !affected.contains(id)
                || results.spill_pass().has_run(id)
                || results.spill_pass().loops.wanted(id).is_some()
                || self.held_cells(id).is_some();
            if results.has(id) || has_had_one {
                open.extend(self.open_readers(id, results));
            }
        }
    }

    /// The formulas that can still change and read what `id` shows, or a cell that it
    /// can fill: a spill that is refused or started again fills none at the moment.
    fn open_readers(&self, id: FormulaId, results: &mut FormulaResults) -> Vec<FormulaId> {
        let spill_pass = results.spill_pass();
        let is_spill = spill_pass.spills.ids.contains(id);
        let can_fill = is_spill.then(|| self.fillable_cells(id)).flatten();
        let cells: Vec<_> = self
            .result_cells(id)
            .into_iter()
            .chain(spill_pass.loops.wanted(id))
            .chain(can_fill)
            .flat_map(cells_of)
            .collect();
        let mut readers = self.readers_of(&cells, spill_pass);
        readers.retain(|&reader| !spill_pass.loops.is_closed(reader));
        readers
    }

    /// Records the cells that the spills want whose size only a run tells, as it is
    /// when the loop starts, and returns these spills. Each one of the pass is asked
    /// once.
    fn size_open_spills(
        &self,
        start: LoopStart,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<FormulaId> {
        let mut asked = std::mem::take(&mut results.spill_pass().spills.unsized_ids);
        for &id in &asked {
            let anchor = self.pending_anchor(id, results);
            if results.has(id) {
                continue;
            }
            let mut pass = EvalPass { affected, results };
            let wanted = anchor.and_then(|at| self.search_size(at, start, &mut pass));
            if let Some(area) = wanted {
                let spill_pass = results.spill_pass();
                spill_pass.loops.want(id, area);
                spill_pass.spills.reach.push(area, id);
            }
        }
        asked.retain(|&id| results.spill_pass().loops.wanted(id).is_some());
        asked
    }

    /// Has the readers of the cells that `anchor` wants run again. It fills none,
    /// because it reads a loop, but it belongs to that loop if a member reads them.
    /// Each spill asks once in a pass.
    #[cold]
    #[inline(never)]
    pub(super) fn ask_loops_beside(
        &self,
        anchor: PendingAnchor,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        if !results.spill_pass().loops.announce(anchor.id) {
            return;
        }
        let mut pass = EvalPass { affected, results };
        let Some(area) = self.search_size(anchor, LoopStart::Empty, &mut pass) else {
            return;
        };

        let spill_pass = results.spill_pass();
        spill_pass.loops.want(anchor.id, area);
        spill_pass.spills.reach.push(area, anchor.id);
        let filled = cells_of(area).filter(|&cell| cell != anchor.key);
        spill_pass
            .changed
            .extend(filled.map(|cell| (cell, anchor.id)));
    }

    /// The formulas without a result that `id` reads as the loop starts. An empty cell
    /// that one of the spills filled before, or can fill, counts as a read of it.
    fn leads_to(
        &mut self,
        id: FormulaId,
        start: LoopStart,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> FormulaWork {
        let mut areas = self.named_areas(id);
        loop {
            let mut watched = Self::late_areas(id, results);
            watched.extend(self.fillers_of(id, &areas, results));
            let marked = self.mark_empty_cells(&watched);
            let run = self.search_run(id, start, watched, &mut EvalPass { affected, results });
            self.unmark(marked);

            // OFFSET and INDIRECT can lead to a spill that only this run tells.
            let known = areas.len();
            let mut new = run.chose;
            new.retain(|area| !areas.contains(area));
            areas.append(&mut new);
            if areas.len() == known {
                return run.read;
            }
        }
    }

    /// Ends the loop that `chain` closes through the cells of a spill, or returns
    /// the formulas that have to run before that.
    #[inline(never)]
    pub(in crate::eval) fn break_loop(
        &mut self,
        chain: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Result<(), NeededFirst> {
        let formulas = self.whole_loop(chain, affected, results)?;
        let mut open = self.joined_loop(formulas, results);
        affected.extend(open.formulas.iter().copied());
        let spill_pass = results.spill_pass();
        let mut came_back = true;
        for &id in &open.spills {
            if let Some(area) = self.result_cells(id) {
                spill_pass.loops.want(id, area);
            }
            came_back &= !open.has_array || !spill_pass.loops.restart(id);
        }

        // Without an array, a loop that iterates goes on from what it showed.
        came_back |= self.circular.is_iterating() && !open.has_array;
        let is_alone = open.has_array && open.spills.len() == open.formulas.len();
        let limits = self.circular.limits();
        if let Some(swept) = limits.filter(|_| came_back && !is_alone) {
            if !self.iterate_spill_loop(&mut open, swept, affected, results) {
                return Ok(());
            }
        } else {
            for &id in &open.spills {
                self.empty_spill(id, results.spill_pass());
                self.store_formula_result(id, Value::Blank);
                self.take_back(id, affected, results);
            }
            if came_back {
                self.show_loop(&open, results);
            } else {
                self.run_loop_again(&open.formulas, affected, results);
            }
        }

        if came_back {
            results.spill_pass().loops.note_settled(&open.formulas);
        }
        self.send_readers_back(None, affected, results);
        if came_back {
            let spill_pass = results.spill_pass();
            let areas = open
                .spills
                .iter()
                .filter_map(|&id| spill_pass.loops.wanted(id));
            let wanted = Some(areas.collect());
            let formulas = open.formulas;
            self.circular.add_spill_loop(SpillLoop { formulas, wanted });
        }
        Ok(())
    }

    /// The loop that `formulas` form. While loops iterate, and once formulas took turns
    /// with a spill, with those that one of them was in before. Not for spills alone
    /// without iteration: the others show their 0 then, and these have to show one, too.
    fn joined_loop(
        &mut self,
        mut formulas: Vec<FormulaId>,
        results: &mut FormulaResults,
    ) -> OpenLoop {
        let spill_pass = results.spill_pass();
        let has_value = |id: &FormulaId| !spill_pass.spills.ids.contains(*id);
        let took_turns = formulas.iter().any(has_value) && spill_pass.loops.are_joined(&formulas);
        if self.circular.is_iterating() || took_turns {
            formulas = self.join_loops(formulas, results);
        }

        let spill_pass = results.spill_pass();
        // They still wait for the spills outside the loop.
        for &id in &formulas {
            let late = spill_pass.late.get_or_insert(id, Vec::new());
            late.retain(|known| !formulas.contains(&known.spill));
        }
        let all = &spill_pass.spills.ids;
        let spills: Vec<_> = formulas
            .iter()
            .copied()
            .filter(|&id| all.contains(id))
            .collect();
        let has_array = spills.iter().any(|&id| self.has_array(id, results));
        OpenLoop {
            formulas,
            spills,
            has_array,
        }
    }

    /// Has `id` run again. When it only now joins the pass, the loop that it was in
    /// before comes with it, as in [`Self::select_known_loops`].
    pub(super) fn run_again(
        &mut self,
        id: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        if !affected.contains(id) {
            if let Some(known) = self.circular.take_spill_loop_of(id) {
                self.run_loop_again(&known.formulas, affected, results);
            }
        }
        self.take_back(id, affected, results);
    }

    fn run_loop_again(
        &self,
        formulas: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        for &id in formulas {
            results.spill_pass().loops.open(id);
            self.take_back(id, affected, results);
            self.note_result_change(id, results.spill_pass());
        }
    }

    /// Adds the loops to `formulas` that one of them was in during this pass, and
    /// has all of them iterate again. One that still runs ends its loop itself.
    fn join_loops(
        &mut self,
        formulas: Vec<FormulaId>,
        results: &mut FormulaResults,
    ) -> Vec<FormulaId> {
        let joined = results.spill_pass().loops.join(&formulas).to_vec();
        let mut found = FormulaWork::default();
        found.extend(formulas);
        found.extend(
            joined
                .into_iter()
                .filter(|&id| !results.visiting.contains(id)),
        );
        let all = self.in_rows(&found);
        for &id in &all {
            if results.spill_pass().loops.open(id) {
                self.circular.take_spill_loop_of(id);
            }
        }
        all
    }

    /// Opens the settled loops of `chain`, whose formulas take turns with a spill, and
    /// has all of them stay one loop from now on. Returns them. Spills that still take
    /// turns after their loop was settled are a loop on their own.
    pub(super) fn join_turns(
        &mut self,
        mut chain: Vec<FormulaId>,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<FormulaId> {
        let spill_pass = results.spill_pass();
        let is_settled_spill = |&id: &FormulaId| {
            spill_pass.spills.ids.contains(id)
                && spill_pass.loops.are_settled_together(id, chain[0])
        };
        if chain.iter().all(is_settled_spill) {
            return chain;
        }
        for at in 0..chain.len() {
            if let Some(known) = self.circular.take_spill_loop_of(chain[at]) {
                self.run_loop_again(&known.formulas, affected, results);
                chain.extend(known.formulas);
            }
        }
        results.spill_pass().loops.join(&chain).to_vec()
    }

    /// Whether `id` is in a loop that was settled without `spill`.
    pub(super) fn is_settled_without(
        &self,
        id: FormulaId,
        spill: FormulaId,
        spill_pass: &SpillPass,
    ) -> bool {
        spill_pass.loops.is_settled(id) && !spill_pass.loops.are_settled_together(id, spill)
    }

    /// Opens the settled loop of `id` again, because the spill `outside` changed
    /// what `id` read. `false` while the loop is still being swept.
    pub(super) fn reopen_loop(
        &mut self,
        id: FormulaId,
        outside: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        results.spill_pass().loops.note_opened(id, outside);
        let settled = self.circular.take_spill_loop_of(id);
        if let Some(known) = &settled {
            self.run_loop_again(&known.formulas, affected, results);
        }
        settled.is_some()
    }

    /// Gives the formulas of a loop that don't spill the 0 that Excel shows
    /// there. Its spills read it as that number. A loop of spills alone has
    /// none, so there the spills show 0. In a loop without a spill, all show it, and
    /// so does what reads them.
    fn show_loop(&mut self, open: &OpenLoop, results: &mut FormulaResults) {
        let is_alone = !open.has_array || open.spills.len() == open.formulas.len();
        let is_iterating = self.circular.is_iterating();
        let shown = if is_alone && !is_iterating {
            Value::Error(FormulaError::Circular)
        } else {
            Value::Number(0.0)
        };
        let is_shown = |id: &&FormulaId| is_alone || !open.spills.contains(id);
        for &id in open.formulas.iter().filter(is_shown) {
            results.spill_pass().loops.close(id);
            self.note_result_change(id, results.spill_pass());
            self.settle_result(id, shown.clone(), results);
            if is_iterating {
                self.circular.insert(id);
            }
        }
    }

    /// Sweeps a loop from empty cells until it settles, and keeps its values for
    /// the rest of the pass, so the result doesn't depend on what the loop held
    /// before. `false` when a member refuted a guess: the loop is found again
    /// without it.
    fn iterate_spill_loop(
        &mut self,
        open: &mut OpenLoop,
        limits: IterationLimits,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        loop {
            let swept = self.sweep_from_start(open, limits, affected, results);
            if swept.len() == open.formulas.len() || !results.unfinished.is_run_complete() {
                break;
            }
            // What a formula reads can change with the values. One that joins has the
            // loop start over with all of them.
            let formulas = self.formula_ids(&swept).collect();
            *open = self.joined_loop(formulas, results);
        }

        let is_settled = results.unfinished.is_run_complete();
        for &id in &open.formulas {
            self.note_result_change(id, results.spill_pass());
            if !is_settled {
                results.spill_pass().loops.open(id);
                self.take_back(id, affected, results);
            }
        }
        is_settled
    }

    /// Gives the formulas of `open` the values that they start from, and sweeps them.
    /// Returns all members.
    fn sweep_from_start(
        &mut self,
        open: &OpenLoop,
        limits: IterationLimits,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<AbsCellKey> {
        for &id in &open.formulas {
            results.unsettle(id);
            let start = if !open.has_array {
                self.shown_before(id, results)
            } else if open.spills.contains(&id) {
                self.empty_spill(id, results.spill_pass());
                Value::Blank
            } else {
                Value::Number(0.0)
            };
            results.spill_pass().loops.close(id);
            self.settle_result(id, start, results);
        }

        // Excel makes as many sweeps for a loop with a spill, but goes on from what
        // typing its formulas had shown. This one starts from empty cells, one sweep
        // before that.
        let locations = open
            .formulas
            .iter()
            .map(|&id| self.formula_slots.location(id));
        let members: Vec<AbsCellKey> = locations.flatten().collect();
        let sweeps = limits.max_iterations() + u32::from(open.has_array);
        self.sweep_loop(members, sweeps, affected, results)
    }

    /// What `id` showed before the pass.
    pub(in crate::eval) fn shown_before(
        &self,
        id: FormulaId,
        results: &mut FormulaResults,
    ) -> Value {
        let location = self.formula_slots.location(id);
        let shown = location.map_or(Value::Blank, |cell| self.starting_value(cell));
        results.spill_pass().loops.start_of(id, shown)
    }

    /// Runs the spill `id` once more for [`Self::sweep_loop`]. Whether its cells
    /// stayed the same and moved less than `limits` allow.
    pub(in crate::eval) fn sweep_spill(
        &mut self,
        id: FormulaId,
        limits: IterationLimits,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let (area_before, before) = self.spilled_values(id);
        results.unsettle(id);
        self.run_spill(id, affected, results);
        let (area, after) = self.spilled_values(id);
        let mut cells = before.iter().zip(&after);
        area == area_before && !cells.any(|(last, next)| limits.moved(last, next))
    }

    /// The cells that the spill `id` fills, and their values.
    fn spilled_values(&self, id: FormulaId) -> SpilledValues {
        let area = self.result_cells(id);
        let cells = area.into_iter().flat_map(cells_of);
        (area, cells.map(|cell| self.starting_value(cell)).collect())
    }

    fn note_result_change(&self, id: FormulaId, spill_pass: &mut SpillPass) {
        spill_pass
            .changed
            .extend(self.formula_slots.location(id).map(|key| (key, id)));
    }

    /// Clears the spill of `id`, whose result is about to be another one or
    /// already is.
    pub(super) fn empty_spill(&mut self, id: FormulaId, spill_pass: &mut SpillPass) {
        if let Some(key) = self.formula_slots.location(id) {
            self.clear_spill(key, spill_pass);
            let data = &mut self.sheets[key.sheet];
            data.spill.forget(key.local(), &mut data.cells);
        }
    }
}
