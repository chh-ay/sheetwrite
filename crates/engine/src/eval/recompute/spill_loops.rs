//! Loops that close through the cells of a spill, and what their formulas show.
//!
//! A loop can be left over from an earlier state of the workbook. So its formulas
//! become a group that starts once more from empty cells, which no earlier state can
//! influence; see [`super::waits`]. If the loop closes again, it belongs to the sheet.
//! As in Excel, its formulas that don't spill then show 0, and its spills run again
//! with that 0. Spills that form a loop on their own show 0 themselves. That holds
//! until something outside the group changes what one of the formulas read.

use super::spill_order::{cells_in, PendingAnchor};
use crate::eval::loop_members::OpenReads;
use crate::eval::unfinished::LoopStart;
use crate::eval::*;
use crate::store::circular::SpillLoop;
use crate::types::CellKey;

type SpilledValues = (Option<CellRange>, Vec<Value>);

/// What the search finds for a loop.
struct FoundLoop {
    formulas: Vec<FormulaId>,
    /// Formulas beside it that have to run before it ends: what a member reads can
    /// depend on them.
    beside: Vec<FormulaId>,
}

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
    /// only say who can't have a result yet, because it may rest on the loop.
    fn whole_loop(
        &mut self,
        chain: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> FoundLoop {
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
            let reads = OpenReads::from_roots(&roots, &mut |id| {
                self.leads_to(id, start, affected, results)
            });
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
            let spill_pass = results.spill_pass();
            if spill_pass.spills.ids.contains(id) && !spill_pass.waits.are_together(id, chain[0]) {
                spill_pass.waits.add_cause(id, chain[0]);
            }
            self.take_back(id, affected, results);
        }

        let of_chain = |members: &&Vec<FormulaId>| members.iter().any(|id| chain.contains(id));
        let mut found = FormulaWork::default();
        found.extend(reads.loops().iter().filter(of_chain).flatten().copied());
        if found.is_empty() {
            // It closed only through what its spills held before.
            found.extend(chain.iter().copied());
        }

        // With the values of its run, a formula beside the loop can lead to a member,
        // although it did not from empty cells. Then the wait closes a circle with it.
        let mut unread: Vec<(FormulaId, FormulaId)> = reads.beside(&found).collect();
        unread.retain(|&(member, read)| {
            matches!(start, LoopStart::Empty)
                && results.can_go_first(read)
                && results.spill_pass().waits.wait_for(member, read)
        });
        let beside: Vec<FormulaId> = unread.into_iter().map(|(_, read)| read).collect();
        // None of its spills runs before them, also not on a guess.
        let spill_pass = results.spill_pass();
        for id in found.ids().filter(|&id| spill_pass.spills.ids.contains(id)) {
            spill_pass.waits.note_reads(id, &beside);
        }
        FoundLoop {
            formulas: self.in_rows(&found),
            beside,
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
            // Nothing has a result that rests on a formula that never had one. In a group,
            // one that started again had it.
            let has_had_one = !affected.contains(id)
                || results.has(id)
                || results.spill_pass().has_run(id)
                || results.spill_pass().waits.group_of(id).is_some();

            if !has_had_one && self.held_cells(id).is_none() {
                continue;
            }
            let mut readers = self.open_readers(id, results);
            if !has_had_one {
                // It joined the pass later, so some may rest on its cells from the last one.
                readers.retain(|&reader| results.has(reader) || !affected.contains(reader));
            }
            open.extend(readers);
        }
    }

    /// The formulas that can still change and read what `id` shows, or a cell that it
    /// can fill: a spill that is refused or started again fills none at the moment.
    fn open_readers(&self, id: FormulaId, results: &mut FormulaResults) -> Vec<FormulaId> {
        let spill_pass = results.spill_pass();
        let is_spill = spill_pass.spills.ids.contains(id);
        let can_fill = is_spill.then(|| self.fillable_cells(id)).flatten();
        let areas = [self.result_cells(id), spill_pass.waits.wanted(id), can_fill];
        let cells = areas.map(|area| cells_in(area.as_slice())).concat();
        let mut readers = self.readers_of(&cells, spill_pass);
        readers.retain(|&reader| !spill_pass.waits.is_fixed(reader));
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
                spill_pass.waits.want(id, area);
                spill_pass.spills.reach.push(area, id);
            }
        }
        asked.retain(|&id| results.spill_pass().waits.wanted(id).is_some());
        asked
    }

    /// Has the readers of the cells that `anchor` wants run again. It fills none,
    /// because it reads a loop, but it belongs to that loop if a member reads them.
    #[cold]
    #[inline(never)]
    pub(super) fn ask_loops_beside(
        &self,
        anchor: PendingAnchor,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) {
        let mut pass = EvalPass { affected, results };
        let Some(area) = self.search_size(anchor, LoopStart::Empty, &mut pass) else {
            return;
        };

        let spill_pass = results.spill_pass();
        if spill_pass.waits.want(anchor.id, area) {
            spill_pass.spills.reach.push(area, anchor.id);
        }
        let mut filled = cells_in(&[area]);
        filled.retain(|&cell| cell != anchor.key);
        spill_pass
            .changed
            .extend(filled.into_iter().map(|cell| (cell, anchor.id)));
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
            let covered = self.cover(id, &watched);
            let mut pass = EvalPass { affected, results };
            let run = self.search_run(id, start, (watched, covered), &mut pass);
            self.uncover(run.covered);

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

    /// Ends the loop that `chain` closes, unless its formulas first have to start again
    /// as a group, or one of them has to wait for a formula beside the loop.
    #[inline(never)]
    pub(in crate::eval) fn break_loop(
        &mut self,
        chain: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        if self.join_group(chain, affected, results) {
            return;
        }
        let FoundLoop {
            mut formulas,
            beside,
        } = self.whole_loop(chain, affected, results);
        if !beside.is_empty() {
            for &id in chain {
                self.take_back(id, affected, results);
            }
            results.run_first(chain[0], beside);
            return;
        }
        affected.extend(formulas.iter().copied());
        if self.join_group(&formulas, affected, results) {
            return;
        }

        let known = self.swept_as_one(&formulas, results);
        if self.circular.is_iterating() {
            formulas = known;
        }
        let mut open = self.open_loop(formulas, results);
        let is_alone = open.has_array && open.spills.len() == open.formulas.len();
        let is_swept = !is_alone && !results.spill_pass().waits.has_given_up;
        if let Some(limits) = self.circular.limits().filter(|_| is_swept) {
            if !self.iterate_spill_loop(&mut open, limits, affected, results) {
                return;
            }
        } else {
            for &id in &open.spills {
                self.give_up_cells(id, results.spill_pass());
                self.take_back(id, affected, results);
            }
            self.show_loop(&open, results);
        }

        let waits = &mut results.spill_pass().waits;
        waits.note_ended_loop();
        let areas = open.spills.iter().filter_map(|&id| waits.wanted(id));
        let wanted = Some(areas.collect());
        let formulas = open.formulas;
        self.circular.add_spill_loop(SpillLoop { formulas, wanted });
        self.send_readers_back(affected, results);
    }

    /// Makes one group of `formulas`. If it is new and one of them gives an array, all
    /// start again from empty cells, and the result is `true`.
    fn join_group(
        &mut self,
        formulas: &[FormulaId],
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let has_array = formulas.iter().any(|&id| self.has_array(id, results));
        let (group, is_new) = results.spill_pass().waits.join(formulas);
        if !is_new || !has_array {
            return false;
        }
        let members = self.start_group_again(group, affected, results);
        let users = self.users_of(&members, results.spill_pass());
        self.send_all_back(users, affected, results);
        self.send_readers_back(affected, results);
        true
    }

    /// `formulas` and the loops that one of them was in before, row by row. One of those
    /// that still runs ends its loop itself.
    fn swept_as_one(&self, formulas: &[FormulaId], results: &mut FormulaResults) -> Vec<FormulaId> {
        let joined = results.spill_pass().waits.join_loops(formulas).to_vec();
        let mut all = FormulaWork::default();
        all.extend(formulas.iter().copied());
        all.extend(
            joined
                .into_iter()
                .filter(|&id| !results.visiting.contains(id)),
        );
        self.in_rows(&all)
    }

    fn open_loop(&self, formulas: Vec<FormulaId>, results: &mut FormulaResults) -> OpenLoop {
        let all = &results.spill_pass().spills.ids;
        let of_loop = formulas.iter().copied();
        let spills: Vec<_> = of_loop.filter(|&id| all.contains(id)).collect();
        let has_array = spills.iter().any(|&id| self.has_array(id, results));
        OpenLoop {
            formulas,
            spills,
            has_array,
        }
    }

    /// The group of `id`. The formulas of a loop from before the pass become one here,
    /// as [`Self::select_known_loops`] has them run together.
    pub(super) fn group_with_known_loop(
        &mut self,
        id: FormulaId,
        results: &mut FormulaResults,
    ) -> Option<usize> {
        let waits = &mut results.spill_pass().waits;
        waits.group_of(id).or_else(|| {
            let known = self.circular.take_spill_loop_of(id)?;
            Some(waits.join(&self.live(known.formulas)).0)
        })
    }

    fn live(&self, mut formulas: Vec<FormulaId>) -> Vec<FormulaId> {
        formulas.retain(|&id| self.formula_slots.get(id).is_some());
        formulas
    }

    /// Has all formulas of `group` run again from empty cells, as if none of them had
    /// run before. Returns them.
    pub(super) fn start_group_again(
        &mut self,
        mut group: usize,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<FormulaId> {
        let waits = &mut results.spill_pass().waits;
        let mut formulas = waits.members(group).to_vec();
        let mut at = 0;
        while let Some(&id) = formulas.get(at) {
            at += 1;
            let Some(mut known) = self.circular.take_spill_loop_of(id) else {
                continue;
            };
            known.formulas.push(id);
            let (joined, is_new) = waits.join(&self.live(known.formulas));
            if is_new {
                group = joined;
                formulas = waits.members(group).to_vec();
                at = 0;
            }
        }
        waits.start_again(group);

        self.drop_waiting(&formulas, results);
        for &id in &formulas {
            if self.circular.is_iterating() {
                self.shown_before(id, results);
            }
            self.take_back(id, affected, results);
        }
        for &id in &formulas {
            let spill_pass = results.spill_pass();
            if spill_pass.spills.ids.contains(id) {
                self.give_up_cells(id, spill_pass);
            }
        }
        formulas
    }

    /// Empties the cells of the spill `id`, its own among them, and keeps in mind which
    /// ones it wanted.
    pub(super) fn give_up_cells(&mut self, id: FormulaId, spill_pass: &mut SpillPass) {
        if let Some(area) = self.result_cells(id) {
            spill_pass.waits.want(id, area);
        }
        self.empty_spill(id, spill_pass);
        self.store_formula_result(id, Value::Blank);
    }

    /// Gives the formulas of a loop that don't spill the 0 that Excel shows
    /// there. Its spills read it as that number. A loop of spills alone has
    /// none, so there the spills show 0. In a loop without a spill, all show it, and
    /// so does what reads them.
    fn show_loop(&mut self, open: &OpenLoop, results: &mut FormulaResults) {
        let is_alone = !open.has_array || open.spills.len() == open.formulas.len();
        let shown = if is_alone {
            Value::Error(FormulaError::Circular)
        } else {
            Value::Number(0.0)
        };
        let is_shown = |id: &&FormulaId| is_alone || !open.spills.contains(id);
        for &id in open.formulas.iter().filter(is_shown) {
            self.show_in_loop(id, shown.clone(), results);
        }
    }

    /// Has `id` keep `shown` for the rest of the pass. While loops iterate, one that
    /// can't shows 0.
    pub(super) fn show_in_loop(
        &mut self,
        id: FormulaId,
        shown: Value,
        results: &mut FormulaResults,
    ) {
        let is_iterating = self.circular.is_iterating();
        let value = if is_iterating {
            Value::Number(0.0)
        } else {
            shown
        };
        results.spill_pass().waits.fix(id);
        self.note_result_change(id, results.spill_pass());
        self.settle_result(id, value, results);
        if is_iterating {
            self.circular.insert(id);
        }
    }

    /// Sweeps a loop from empty cells until it settles, and keeps its values for
    /// the rest of the pass, so the result doesn't depend on what the loop held
    /// before. `false` when a sweep was void: the loop is found again.
    fn iterate_spill_loop(
        &mut self,
        open: &mut OpenLoop,
        limits: IterationLimits,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        let enclosing = results.spill_pass().waits.swept;
        let is_settled = loop {
            let waits = &mut results.spill_pass().waits;
            waits.swept = Some(waits.join(&open.formulas).0);
            let swept = self.sweep_from_start(open, limits, affected, results);
            let mut formulas = open.formulas.iter();
            let is_void = formulas.any(|&id| Self::is_sweep_void(id, results));
            if is_void || swept.len() == open.formulas.len() {
                break !is_void;
            }
            // What a formula reads can change with the values. One that joins has the
            // loop start over with all of them.
            let members: Vec<_> = self.formula_ids(&swept).collect();
            *open = self.open_loop(self.swept_as_one(&members, results), results);
        };
        let waits = &mut results.spill_pass().waits;
        waits.swept = enclosing;
        if !is_settled {
            waits.count_void_sweep();
        }

        for &id in &open.formulas {
            self.note_result_change(id, results.spill_pass());
            if !is_settled {
                results.spill_pass().waits.unfix(id);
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
            results.spill_pass().waits.fix(id);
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
        results.spill_pass().waits.start_of(id, shown)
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
        let cells = cells_in(area.as_slice()).into_iter();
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
