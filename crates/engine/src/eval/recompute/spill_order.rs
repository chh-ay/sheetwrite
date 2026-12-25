//! Runs the formulas that spill, and those they need.
//!
//! What a spill fills is known only once it ran. So a formula that reads a cell
//! a spill may fill lets that spill go first, unless the spill needs the
//! formula. If a spill changes a cell after a formula may have read it, the
//! formula runs again, and that run shows whether it does read the cell.
//!
//! **Why this ends.** Take a formula and a spill that sends it back. The first
//! time, the formula runs again and is watched. If it reads none of the changed
//! cells, a change of these cells never sends it back again. If it reads one, it
//! runs only after that spill from then on. So a spill that sends it back once more
//! was itself sent back since, and the first cause of that is another pair of a
//! formula and a spill, for the first time. There are only so many pairs, and an
//! area grows only within the sheet.
//!
//! When the spill waits for the formula in turn, they are in a loop. Its formulas
//! start once from empty cells and forget their pairs with each other, each of them
//! only once. When the loop closes again, its formulas keep what they show until a
//! spill outside it changes what one of them read. If that spill waits for the loop
//! in turn, they become one loop for the rest of the pass. So a loop opens again
//! only for a spill that isn't in it, and such loops only grow; see `PassLoops`.

use std::cmp::Reverse;

use super::spill_pass::Wait;
use crate::eval::dependency::visit_direct_readers;
use crate::eval::rectangles::GrowingRectangles;
use crate::eval::unfinished::NeededFirst;
use crate::eval::*;
use crate::formula_slots::FormulaBits;
use crate::sorting::{key96, sort_by_key96};
use crate::spill::SpillState;

/// A formula that runs as a spill.
#[derive(Clone, Copy)]
pub(in crate::eval) struct PendingAnchor {
    pub(in crate::eval) id: FormulaId,
    pub(in crate::eval) key: AbsCellKey,
    /// Whether the result can be one value instead of an array: the formula
    /// reads a spill, or it has one from before an edit left it no array.
    pub(super) can_be_one_value: bool,
}

/// The spills of a pass.
#[derive(Default)]
pub(in crate::eval) struct PassSpills {
    /// The cells that each will probably fill.
    pub(super) reach: GrowingRectangles<FormulaId>,
    pub(super) ids: FormulaBits,
    /// Those whose cells only a run can tell.
    pub(super) unsized_ids: Vec<FormulaId>,
    can_be_one_value: FormulaBits,
}

/// The spills that a formula lets go first.
#[derive(Default)]
pub(in crate::eval) struct SpillsBefore {
    /// They changed cells that it had read.
    pub(in crate::eval) known: Vec<FormulaId>,
    /// They may fill a cell that it reads.
    pub(in crate::eval) possible: Vec<FormulaId>,
}

impl CellStore {
    /// Runs the spills of the pass, and adds the formulas that their cells reach
    /// to it.
    #[inline(never)]
    pub(super) fn run_spills(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        let spills = self.spills_of(affected);
        let mut in_order = spills.reach.entries().to_vec();
        sort_by_key96(&mut in_order, |(cells, _)| {
            key96(cells.sheet.raw(), cells.row_start, cells.col_start)
        });
        results.spill_pass().spills = spills;

        let mut first_time = in_order.into_iter().map(|(_, id)| id);
        loop {
            let again = results.spill_pass().queue.pop().map(|Reverse((_, id))| id);
            let next = again.or_else(|| first_time.next());
            if next.is_none() && results.spill_pass().changed.is_empty() {
                break;
            }
            let Some(id) = next else {
                // The last spill opened a loop again, whose readers don't know yet.
                self.send_readers_back(None, affected, results);
                self.run_stack(affected, results);
                continue;
            };
            if !results.has(id) {
                self.run_spill(id, affected, results);
            }
        }
        results.spill_pass().is_done = true;
    }

    /// Has the next run of `id` record which of the cells it reads that a spill
    /// changed too late for an earlier run. Returns what [`Self::end_watch`] needs.
    #[inline(always)]
    pub(in crate::eval) fn watch(
        &mut self,
        id: FormulaId,
        results: &mut FormulaResults,
    ) -> Vec<AbsCellKey> {
        let watched = Self::late_areas(id, results);
        let marked = self.mark_empty_cells(&watched);
        if !watched.is_empty() {
            results.unfinished.start_watching(watched);
        }
        marked
    }

    /// The cells that spills changed too late for an earlier run of `id`.
    #[inline(always)]
    pub(super) fn late_areas(
        id: FormulaId,
        results: &FormulaResults,
    ) -> Vec<(CellRange, FormulaId)> {
        let spill_pass = results.spill_pass.as_deref();
        let late = spill_pass.and_then(|known| known.late.get(id));
        let changed = late
            .into_iter()
            .flatten()
            .filter_map(|known| Some((known.area?, known.spill)));
        changed.collect()
    }

    /// Puts a calculated blank into the empty cells of `areas`, and returns them:
    /// reads of many cells at once leave calculated ones to the read of a single
    /// cell. [`Self::unmark`] ends it.
    pub(super) fn mark_empty_cells(&mut self, areas: &[(CellRange, FormulaId)]) -> Vec<AbsCellKey> {
        let mut marked = Vec::new();
        for cell in areas.iter().flat_map(|&(area, _)| cells_of(area)) {
            let cells = &mut self.sheets[cell.sheet].cells;
            let (row, column) = (cell.row as usize, cell.column as usize);
            if !cells.contains_cell(row, column) {
                continue;
            }
            let index = cells.index(row, column);
            if cells.source_kind_at(index) == KIND_EMPTY
                && cells.calculated_cell_at(index).is_none()
            {
                cells.set_derived(index, KIND_EMPTY, 0);
                marked.push(cell);
            }
        }
        marked
    }

    pub(super) fn unmark(&mut self, marked: Vec<AbsCellKey>) {
        for cell in marked {
            let cells = &mut self.sheets[cell.sheet].cells;
            let index = cells.index(cell.row as usize, cell.column as usize);
            cells.remove_calculated(index);
        }
    }

    /// Ends [`Self::watch`].
    #[inline(always)]
    pub(in crate::eval) fn end_watch(
        &mut self,
        id: FormulaId,
        marked: Vec<AbsCellKey>,
        results: &mut FormulaResults,
    ) {
        if !results.unfinished.is_watched() {
            return;
        }
        self.unmark(marked);
        let read = results.unfinished.end_watching();
        results.spill_pass().note_read_spills(id, &read);
    }

    /// Adds what reads the formulas in `affected` from place `first` on, directly or
    /// through others. Before place `selected`, only the readers of cells that a
    /// spill fills are missing.
    pub(super) fn select_readers(&self, first: usize, selected: usize, affected: &mut FormulaWork) {
        let Some(index) = self.graph.index() else {
            return;
        };
        let mut place = first;
        while let Some(id) = affected.id_at(place) {
            let mut cells = Vec::new();
            if place >= selected {
                cells.extend(self.formula_slots.location(id));
            }
            place += 1;
            let held = self
                .held_cells(id)
                .filter(|area| (area.row_start, area.col_start) != (area.row_end, area.col_end));
            cells.extend(held.into_iter().flat_map(cells_of));
            if cells.is_empty() {
                continue;
            }
            let keys: Vec<_> = cells.into_iter().map(|cell| (cell, 0)).collect();
            visit_direct_readers(index, &keys, &mut |reader, _| {
                affected.insert(reader);
            });
        }
    }

    /// The formulas of `work` that give an array with a known bound, or still
    /// hold a spill.
    pub(in crate::eval) fn spills_of(&self, work: &FormulaWork) -> PassSpills {
        let mut spills = PassSpills::default();
        for id in work.ids() {
            self.add_spill(id, &mut spills);
        }
        spills
    }

    fn add_spill(&self, id: FormulaId, spills: &mut PassSpills) {
        let formula = self.formula_slots.get(id);
        let Some((entry, key)) = formula.zip(self.formula_slots.location(id)) else {
            return;
        };
        let array = entry.ast.as_ref().filter(|_| entry.produces_array());
        let bound = array.and_then(|ast| self.spill_bound(ast, key.sheet));

        // An edit of the cells it reads can leave a formula no array; its
        // old spill has to go.
        let held = self.sheets[key.sheet].spill.attempt(key.local());
        if bound.is_none() && held.is_none() {
            return;
        }

        let expected = self.expected_range(id);
        if expected.is_none() {
            spills.unsized_ids.push(id);
        }
        let cells = expected.map_or_else(
            || CellRange::of_cell(key),
            |range| spill_cells(key.sheet, range),
        );
        spills.reach.push(cells, id);
        spills.ids.insert(id);
        if entry.has_spill_refs() || bound.is_none() {
            spills.can_be_one_value.insert(id);
        }
    }

    /// The cells that the spill `id` wanted last, or can want at most when it hasn't run.
    /// `None` when only its run can tell.
    fn expected_range(&self, id: FormulaId) -> Option<SpillRange> {
        let key = self.formula_slots.location(id)?;
        let last = self.sheets[key.sheet].spill.attempt(key.local());
        last.or_else(|| {
            let ast = self.formula_slots.get(id)?.ast.as_ref()?;
            let extent = self.spill_bound(ast, key.sheet)?.largest()?;
            SpillRange::new(key.local(), extent.rows, extent.columns)
        })
    }

    /// The cells of [`Self::expected_range`], unless a filled cell keeps the spill out.
    pub(super) fn fillable_cells(&self, id: FormulaId) -> Option<CellRange> {
        let sheet = self.formula_slots.location(id)?.sheet;
        let data = &self.sheets[sheet];
        let range = self.expected_range(id).filter(|&range| {
            SpillState::is_blocked_by_spills_only(range, &data.cells, &data.formulas)
        })?;
        Some(spill_cells(sheet, range))
    }

    /// The spills without a result that can fill a cell in `areas`, each with the cells
    /// that it may fill. Not `id` itself, and none that a filled cell keeps out.
    pub(super) fn fillers_of(
        &self,
        id: FormulaId,
        areas: &[CellRange],
        results: &mut FormulaResults,
    ) -> Vec<(CellRange, FormulaId)> {
        let mut spills: Vec<FormulaId> = Vec::new();
        for &area in areas {
            let meeting = results.spill_pass().spills.reach.all_meeting(area);
            spills.extend(meeting.filter(|&spill| spill != id));
        }
        let mut found = Vec::new();
        spills.retain(|&spill| !results.has(spill));
        for spill in spills {
            let fillable = self.fillable_cells(spill).into_iter();
            let wanted = results.spill_pass().loops.wanted(spill);
            found.extend(fillable.chain(wanted).map(|area| (area, spill)));
        }
        found
    }

    /// The empty cells and the ranges that the formula `id` names.
    pub(super) fn named_areas(&self, id: FormulaId) -> Vec<CellRange> {
        let Some(entry) = self.formula_slots.get(id) else {
            return Vec::new();
        };
        // A spill can't fill a cell that holds something.
        let is_free = |cell: &AbsCellKey| {
            let cells = &self.sheets[cell.sheet].cells;
            let (row, column) = (cell.row as usize, cell.column as usize);
            cells.contains_cell(row, column)
                && cells
                    .loaded_source_at(row, column)
                    .is_none_or(|(kind, _)| kind == KIND_EMPTY)
        };
        let free_cells = entry.reads.cells.iter().filter(|cell| is_free(cell));
        free_cells
            .map(|&cell| CellRange::of_cell(cell))
            .chain(entry.reads.ranges.iter().copied())
            .collect()
    }

    /// Whether `id` gives an array in this pass, or has a spill to give up.
    pub(in crate::eval) fn has_array(&self, id: FormulaId, results: &FormulaResults) -> bool {
        self.pending_anchor(id, results)
            .is_some_and(|anchor| !anchor.can_be_one_value || self.held_cells(id).is_some())
    }

    /// The spill that formula `id` runs as in this pass.
    pub(in crate::eval) fn pending_anchor(
        &self,
        id: FormulaId,
        results: &FormulaResults,
    ) -> Option<PendingAnchor> {
        let spills = &results.spill_pass.as_deref()?.spills;
        if !spills.ids.contains(id) {
            return None;
        }
        Some(PendingAnchor {
            id,
            key: self.formula_slots.location(id)?,
            can_be_one_value: spills.can_be_one_value.contains(id),
        })
    }

    /// The spills without a result that `id` lets go first.
    pub(in crate::eval) fn spills_before(
        &self,
        id: FormulaId,
        results: &mut FormulaResults,
    ) -> SpillsBefore {
        let mut before = SpillsBefore::default();
        let is_open = |spill: FormulaId, all: &FormulaResults| !all.has(spill);
        let Some(spill_pass) = results.spill_pass.as_deref() else {
            return before;
        };
        if spill_pass.is_done || spill_pass.loops.is_closed(id) {
            return before;
        }
        for late in spill_pass.late.get(id).into_iter().flatten() {
            if !is_open(late.spill, results) {
                continue;
            }
            if late.wait != Wait::No {
                before.known.push(late.spill);
                continue;
            }
            if !results.visiting.contains(late.spill) {
                before.possible.push(late.spill);
            }
        }

        for area in self.named_areas(id) {
            let reach = &mut results.spill_pass().spills.reach;
            let mut expected: Vec<_> = reach.all_meeting(area).collect();
            // They were added in the order in which the pass met them.
            sort_by_key96(&mut expected, |&spill| self.key_of(spill));
            before
                .possible
                .extend(expected.into_iter().filter(|&spill| {
                    spill != id && is_open(spill, results) && !results.visiting.contains(spill)
                }));
        }
        before
    }

    /// Takes back every result of the pass that rests on a cell which `spill` just
    /// changed, and adds the readers of these cells that aren't in the pass.
    #[inline(always)]
    pub(in crate::eval) fn send_readers_back(
        &mut self,
        spill: Option<FormulaId>,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let spill_pass = results.spill_pass();
        if !spill_pass.changed.is_empty() || !spill_pass.again.is_empty() {
            self.follow_changes(spill, affected, results);
        }
    }

    #[inline(never)]
    fn follow_changes(
        &mut self,
        spill: Option<FormulaId>,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        let spill_pass = results.spill_pass();
        let again = std::mem::take(&mut spill_pass.again);
        let mut changed = std::mem::take(&mut spill_pass.changed);
        for id in again {
            if results.spill_pass().loops.is_closed(id) {
                continue;
            }
            if let Some(holder) = spill {
                results.spill_pass().note_room(id, holder);
            }
            self.take_back(id, affected, results);
        }

        // By cell. The number of a formula depends on when it was typed.
        sort_by_key96(&mut changed, |&(_, owner)| self.key_of(owner));
        let mut may_change = Vec::new();
        for of_owner in changed.chunk_by(|left, right| left.1 == right.1) {
            let owner = of_owner[0].1;
            let cells: Vec<AbsCellKey> = of_owner.iter().map(|&(cell, _)| cell).collect();
            let areas = cells.iter().map(|&cell| CellRange::of_cell(cell));
            let area = areas.reduce(range_union);
            let readers = self.readers_of(&cells, results.spill_pass()).into_iter();
            // A spill that OFFSET or INDIRECT leads to its own cells runs without
            // them.
            let others = readers.filter(|&id| id != owner);
            may_change.extend(others.filter_map(|id| Some((id, owner, area?))));
        }

        let mut ran_with_old = Vec::new();
        let mut taking_turns = None;
        for (id, owner, area) in may_change {
            let is_settled = self.is_settled_without(id, owner, results.spill_pass());
            let has_old = is_settled || self.has_used(id, affected, results);
            if !has_old || !results.spill_pass().is_outdated_by(id, owner, area) {
                continue;
            }
            if is_settled && !self.reopen_loop(id, owner, affected, results) {
                continue;
            }
            if !is_settled {
                ran_with_old.push((id, owner));
                self.run_again(id, affected, results);
            }
            if taking_turns.is_none() && results.spill_pass().changed_again(id, owner) {
                taking_turns = self.loop_from(id, owner, affected, results.spill_pass());
            }
        }

        while let Some((read, owner)) = ran_with_old.pop() {
            let cell = self.formula_slots.location(read);
            let mut readers = self.readers_of(cell.as_slice(), results.spill_pass());
            readers.retain(|&id| self.send_back(id, owner, affected, results));
            ran_with_old.extend(readers.into_iter().map(|id| (id, owner)));
        }

        let opened_again = results.spill_pass().loops.take_opened_again();
        if let Some((id, owner)) = opened_again.filter(|_| taking_turns.is_none()) {
            taking_turns = self.loop_from(id, owner, affected, results.spill_pass());
        }

        // Each of them has a result before the next one runs, so no run meets this
        // loop. One that still runs meets it itself.
        let is_running = |id: &FormulaId| results.visiting.contains(*id);
        if let Some(chain) = taking_turns.filter(|chain| !chain.iter().any(is_running)) {
            let joined = self.join_turns(chain, affected, results);
            if let Err(NeededFirst(beside)) = self.break_loop(&joined, affected, results) {
                results.run_first(None, beside);
            }
        }
    }

    /// Has `id` run again when it used a result that the spill `owner` changed, or opens
    /// its settled loop. Whether it runs again on its own.
    fn send_back(
        &mut self,
        id: FormulaId,
        owner: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        if self.is_settled_without(id, owner, results.spill_pass()) {
            self.reopen_loop(id, owner, affected, results);
            return false;
        }
        let has_used = self.has_used(id, affected, results);
        if has_used {
            self.run_again(id, affected, results);
        }
        has_used
    }

    /// The formulas from `reader` to the spill `spill`, each reading the one before
    /// it, if there is such a way in this pass.
    #[cold]
    #[inline(never)]
    fn loop_from(
        &self,
        reader: FormulaId,
        spill: FormulaId,
        affected: &FormulaWork,
        spill_pass: &mut SpillPass,
    ) -> Option<Vec<FormulaId>> {
        let mut found = vec![(reader, 0)];
        let mut seen = FormulaBits::default();
        seen.insert(reader);
        let mut at = 0;
        while let Some(&(id, _)) = found.get(at) {
            if id == spill {
                let before = |&place: &usize| (place != 0).then(|| found[place].1);
                let back = std::iter::successors(Some(at), before);
                let mut chain: Vec<_> = back.map(|place| found[place].0).collect();
                chain.reverse();
                return Some(chain);
            }

            let filled: Vec<_> = self
                .result_cells(id)
                .into_iter()
                .flat_map(cells_of)
                .collect();

            let mut readers = self.readers_of(&filled, spill_pass);
            readers.extend(spill_pass.waiting_for(id));
            readers.extend(spill_pass.loops.resting_on(id));
            readers.retain(|&next| affected.contains(next) && seen.insert(next));
            found.extend(readers.into_iter().map(|next| (next, at)));
            at += 1;
        }
        None
    }

    pub(super) fn readers_of(
        &self,
        cells: &[AbsCellKey],
        spill_pass: &mut SpillPass,
    ) -> Vec<FormulaId> {
        let mut readers = spill_pass.choosers_of(cells);
        if let Some(index) = self.graph.index() {
            let keys: Vec<_> = cells.iter().map(|&cell| (cell, 0)).collect();
            visit_direct_readers(index, &keys, &mut |id, _| readers.push(id));
        }
        readers
    }

    /// Whether the result of `id` may rest on what its cells held. One that has yet
    /// to run reads them as they are then.
    fn has_used(
        &self,
        id: FormulaId,
        affected: &FormulaWork,
        results: &mut FormulaResults,
    ) -> bool {
        (results.has(id) || !affected.contains(id))
            && !results.visiting.contains(id)
            && !results.spill_pass().loops.is_closed(id)
    }

    /// Sorts formulas by their cells.
    fn key_of(&self, id: FormulaId) -> u128 {
        let cell = self.formula_slots.location(id);
        cell.map_or(0, |at| key96(at.sheet.raw(), at.row, at.column))
    }

    pub(super) fn join_pass(
        &self,
        id: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        if affected.insert(id) {
            let mut spills = std::mem::take(&mut results.spill_pass().spills);
            self.add_spill(id, &mut spills);
            results.spill_pass().spills = spills;
        }
    }

    /// Has `id` run again.
    pub(super) fn take_back(
        &self,
        id: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        self.join_pass(id, affected, results);
        results.unsettle(id);
        let spill_pass = results.spill_pass();
        if spill_pass.spills.ids.contains(id) {
            spill_pass.queue.push(Reverse((self.key_of(id), id)));
        }
    }
}

pub(in crate::eval) const fn spill_cells(sheet: SheetHandle, range: SpillRange) -> CellRange {
    let rect = range.rect();
    CellRange::new(
        sheet,
        rect.row_start,
        rect.col_start,
        rect.row_end,
        rect.col_end,
    )
}

/// The cells of `area`.
pub(super) fn cells_of(area: CellRange) -> impl Iterator<Item = AbsCellKey> {
    (area.row_start..=area.row_end).flat_map(move |row| {
        (area.col_start..=area.col_end)
            .map(move |column| AbsCellKey::from_local(area.sheet, (row, column)))
    })
}
