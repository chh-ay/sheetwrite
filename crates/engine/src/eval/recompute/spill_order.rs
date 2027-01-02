//! Runs the formulas that spill, and those they need.
//!
//! What a spill fills is known only once it ran. So a formula that reads a cell
//! a spill may fill lets that spill go first, unless the spill needs the
//! formula. If a spill changes a cell after a formula may have read it, the
//! formula runs again, and that run shows whether it does read the cell. If so, it
//! waits for that spill from then on. [`super::waits`] says why this ends.

use std::cmp::Reverse;

use super::waits::Waits;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::dependency::{readers_of_area, visit_direct_readers};
use crate::eval::rectangles::GrowingRectangles;
use crate::eval::unfinished::CoveredCell;
use crate::eval::*;
use crate::formula_slots::{FormulaBits, FormulaMap};
use crate::graph::DirtyRect;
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
    /// Those whose size only a run can tell.
    pub(super) unsized_ids: Vec<FormulaId>,
    can_be_one_value: FormulaBits,
    /// What [`CellStore::reachable_cells`] found, which no calculation changes.
    reachable: FormulaMap<Option<CellRange>>,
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
        #[cfg(test)]
        if LOOP_TRIAL.get() == LoopTrial::OneGroup {
            let all: Vec<FormulaId> = affected.ids().collect();
            results.spill_pass().waits.join(&all);
        }

        let mut first_time = in_order.into_iter().map(|(_, id)| id);
        loop {
            let again = results.spill_pass().queue.pop().map(|Reverse((_, id))| id);
            let Some(id) = again.or_else(|| first_time.next()) else {
                break;
            };
            if !results.has(id) {
                self.run_on_stack(id, affected, results);
            }
        }
        results.spill_pass().is_done = true;
    }

    /// Has the next run of `id` record which of the cells it reads that a spill
    /// changed too late for an earlier run. [`Self::end_watch`] ends it.
    #[inline(always)]
    pub(in crate::eval) fn watch(&mut self, id: FormulaId, results: &mut FormulaResults) {
        let watched = Self::late_areas(id, results);
        if !watched.is_empty() {
            let covered = self.cover(id, &watched);
            results.unfinished.start_watching(watched, covered);
        }
    }

    /// The cells that spills changed too late for an earlier run of `id`.
    #[inline(always)]
    pub(super) fn late_areas(
        id: FormulaId,
        results: &FormulaResults,
    ) -> Vec<(CellRange, FormulaId)> {
        let spill_pass = results.spill_pass.as_deref().into_iter();
        spill_pass
            .flat_map(|known| known.waits.late_areas(id))
            .collect()
    }

    /// Covers the cells of `areas` for a run of `id`, blank and filled ones, except
    /// those of its own spill, which it empties itself. [`Self::uncover`] ends it.
    pub(in crate::eval) fn cover(
        &mut self,
        id: FormulaId,
        areas: &[(CellRange, FormulaId)],
    ) -> Vec<CoveredCell> {
        let mut covered: Vec<CoveredCell> = Vec::new();
        if areas.is_empty() {
            return covered;
        }

        let own = self.held_cells(id);
        let ranges: Vec<_> = areas.iter().map(|&(area, _)| area).collect();
        for cell in cells_in(&ranges) {
            let cells = &mut self.sheets[cell.sheet].cells;
            let (row, column) = (usize_from_u32(cell.row), usize_from_u32(cell.column));
            if !cells.contains_cell(row, column) || own.is_some_and(|area| area.contains(cell)) {
                continue;
            }

            let index = cells.index(row, column);
            let value = cells.calculated_cell_at(index);
            // Two areas can share a cell.
            let is_covered = value.is_some_and(|(kind, _)| kind == KIND_FORMULA);
            if cells.source_kind_at(index) == KIND_EMPTY && !is_covered {
                cells.cover_watched(index, covered.len());
                covered.push((cell, value));
            }
        }
        covered
    }

    pub(in crate::eval) fn uncover(&mut self, covered: Vec<CoveredCell>) {
        for (cell, value) in covered {
            let cells = &mut self.sheets[cell.sheet].cells;
            let index = cells.index(usize_from_u32(cell.row), usize_from_u32(cell.column));
            cells.uncover_watched(index, value);
        }
    }

    /// Ends [`Self::watch`].
    #[inline(always)]
    pub(in crate::eval) fn end_watch(&mut self, id: FormulaId, results: &mut FormulaResults) {
        if !results.unfinished.is_watched() {
            return;
        }
        let covered = results.unfinished.take_covered();
        self.uncover(covered);
        let read = results.unfinished.end_watching();
        // With a placeholder for what it lacks, it can read what it won't read then.
        if results.unfinished.is_run_complete() {
            results.spill_pass().waits.note_reads(id, &read);
        }
    }

    /// Adds what reads the formulas in `affected` from place `first` on, directly or
    /// through others.
    pub(super) fn select_readers(&self, first: usize, affected: &mut FormulaWork) {
        let Some(index) = self.graph.index() else {
            return;
        };
        let mut place = first;
        while let Some(id) = affected.id_at(place) {
            place += 1;
            let mut cells: Vec<_> = self.formula_slots.location(id).into_iter().collect();
            let held = self
                .held_cells(id)
                .filter(|area| (area.row_start, area.col_start) != (area.row_end, area.col_end));
            cells.append(&mut cells_in(held.as_slice()));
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

        if bound.is_none_or(|size| size.known().is_none()) {
            spills.unsized_ids.push(id);
            let reach = array.zip(bound).and_then(|(ast, size)| {
                let most = self.largest_open_extent(ast, key.sheet, size)?;
                Some(self.cells_up_to(key, most))
            });
            spills.reachable.get_or_insert(id, reach);
        }
        // The cells that it wanted last, or can want at most when it hasn't run.
        let expected = held.or_else(|| {
            let extent = bound?.largest()?;
            SpillRange::new(key.local(), extent.rows, extent.columns)
        });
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

    /// Whether one of `spills` reads a cell that a formula gives or a spill fills, or that
    /// one of them wants. One that reads only typed values can't be in a loop.
    pub(super) fn has_dependent_spill(&self, spills: &mut PassSpills) -> bool {
        let ids: Vec<FormulaId> = spills.reach.entries().iter().map(|&(_, id)| id).collect();
        // A run can have told a size that nobody knew when the pass began.
        for &id in &ids {
            let wanted = self.formula_slots.location(id).and_then(|key| {
                let range = self.sheets[key.sheet].spill.attempt(key.local())?;
                Some(spill_cells(key.sheet, range))
            });
            for cells in wanted.into_iter().chain(self.reachable_cells(id, spills)) {
                spills.reach.push(cells, id);
            }
        }
        let entries = ids.into_iter().filter_map(|id| self.formula_slots.get(id));
        entries.into_iter().any(|entry| {
            let cells = entry.reads.cells.iter().copied().map(CellRange::of_cell);
            let mut areas = cells.chain(entry.reads.ranges.iter().copied());
            entry.has_spill_refs() || areas.any(|area| self.holds_results(area, spills))
        })
    }

    fn holds_results(&self, area: CellRange, spills: &mut PassSpills) -> bool {
        let SheetData {
            formulas, spill, ..
        } = &self.sheets[area.sheet];
        let rect = DirtyRect {
            row_start: area.row_start,
            col_start: area.col_start,
            row_end: area.row_end,
            col_end: area.col_end,
        };
        let mut in_area = formulas.iter_in(rect, &self.formula_slots);
        in_area.next().is_some()
            || !spill.complete_over(rect).is_empty()
            || spills.reach.all_meeting(area).next().is_some()
    }

    /// The cells that the spill `id` fills whatever it reads, unless a filled cell keeps
    /// it out. `None` when only its run can tell.
    pub(super) fn fillable_cells(&self, id: FormulaId) -> Option<CellRange> {
        let key = self.formula_slots.location(id)?;
        let ast = self.formula_slots.get(id)?.ast.as_ref()?;
        let size = self.spill_bound(ast, key.sheet)?.known()?;
        self.if_free(
            key.sheet,
            SpillRange::new(key.local(), size.rows, size.columns)?,
        )
    }

    /// The cells that the spill `id` could fill at most, when only its run can tell which
    /// it does. An edited sheet can rest where it fills few of them, and the same sheet
    /// built anew can pass through a state where it fills more.
    fn reachable_cells(&self, id: FormulaId, spills: &mut PassSpills) -> Option<CellRange> {
        if spills.ids.contains(id) || spills.reachable.get(id).is_some() {
            return spills.reachable.get(id).copied().flatten();
        }
        let key = self.formula_slots.location(id)?;
        let entry = self.formula_slots.get(id)?;
        let ast = entry.ast.as_ref().filter(|_| entry.produces_array())?;
        let bound = self.spill_bound(ast, key.sheet)?;
        let most = self.largest_open_extent(ast, key.sheet, bound);
        let reach = most.map(|extent| self.cells_up_to(key, extent));
        *spills.reachable.get_or_insert(id, reach)
    }

    /// The cells of `most` rows and columns from `key` on, as far as the sheet goes.
    fn cells_up_to(&self, key: AbsCellKey, most: Extent) -> CellRange {
        let cells = &self.sheets[key.sheet].cells;
        let last = |first: u32, count: usize, size: usize| {
            let end = usize_from_u32(first) + count.max(1);
            u32_from_usize(end.min(size).max(1) - 1).max(first)
        };
        CellRange {
            sheet: key.sheet,
            row_start: key.row,
            col_start: key.column,
            row_end: last(key.row, most.rows, cells.row_count()),
            col_end: last(key.column, most.columns, cells.n_cols()),
        }
    }

    /// What reads a cell that the spill `id` could fill, as [`Self::reachable_cells`].
    pub(super) fn readers_within_reach(
        &self,
        id: FormulaId,
        spill_pass: &mut SpillPass,
    ) -> Vec<FormulaId> {
        let reach = self.reachable_cells(id, &mut spill_pass.spills);
        let Some((area, index)) = reach.zip(self.graph.index()) else {
            return Vec::new();
        };
        let written = readers_of_area(&self.sheets, &self.formula_slots, index, area);
        written
            .ids()
            .chain(spill_pass.choosers_into(area))
            .collect()
    }

    /// The cells of `range`, unless one of them is filled by something other than a
    /// spill.
    pub(in crate::eval) fn if_free(
        &self,
        sheet: SheetHandle,
        range: SpillRange,
    ) -> Option<CellRange> {
        let data = &self.sheets[sheet];
        SpillState::is_blocked_by_spills_only(range, &data.cells, &data.formulas)
            .then(|| spill_cells(sheet, range))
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
            let wanted = results.spill_pass().waits.wanted(spill);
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
            let (row, column) = (usize_from_u32(cell.row), usize_from_u32(cell.column));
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

    /// The spills without a result that `id` lets go first, and the other formulas that
    /// it waits for.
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
        if spill_pass.is_done || spill_pass.waits.is_fixed(id) {
            return before;
        }
        for (other, is_known) in spill_pass.waits.before(id) {
            if !is_open(other, results) {
                continue;
            }
            if is_known {
                before.known.push(other);
                continue;
            }
            if !results.visiting.contains(other) {
                before.possible.push(other);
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

    /// Takes back every result of the pass that rests on a cell which the last spill
    /// changed, and adds the readers of these cells that aren't in the pass.
    #[inline(always)]
    pub(in crate::eval) fn send_readers_back(
        &mut self,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        loop {
            let spill_pass = results.spill_pass();
            if spill_pass.changed.is_empty() && spill_pass.again.is_empty() {
                return;
            }
            if spill_pass.waits.has_given_up {
                self.show_rest_as_loop(affected, results);
            } else {
                self.follow_changes(affected, results);
            }
        }
    }

    /// Has the formulas show a loop that rest on the changes so far, instead of running
    /// again.
    #[cold]
    #[inline(never)]
    fn show_rest_as_loop(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        let spill_pass = results.spill_pass();
        spill_pass.again.clear();
        let changed = std::mem::take(&mut spill_pass.changed);
        let cells: Vec<AbsCellKey> = changed.into_iter().map(|(cell, _)| cell).collect();
        for id in self.readers_of(&cells, results.spill_pass()) {
            let is_fixed = results.spill_pass().waits.is_fixed(id);
            if is_fixed || !self.has_used(id, affected, results) {
                continue;
            }
            self.join_pass(id, affected, results);
            if results.spill_pass().spills.ids.contains(id) {
                self.give_up_cells(id, results.spill_pass());
            }
            self.show_in_loop(id, Value::Error(FormulaError::Circular), results);
        }
    }

    /// Follows the changes so far. A group that starts again makes new ones.
    #[inline(never)]
    fn follow_changes(&mut self, affected: &mut FormulaWork, results: &mut FormulaResults) {
        let spill_pass = results.spill_pass();
        let again = std::mem::take(&mut spill_pass.again);
        let mut changed = std::mem::take(&mut spill_pass.changed);
        for (id, holder) in again {
            if self.has_used(id, affected, results) {
                results.spill_pass().waits.wait_for(id, holder);
                self.send_back(id, holder, affected, results);
            }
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

        for (id, owner, area) in may_change {
            if self.has_used(id, affected, results)
                && results.spill_pass().waits.is_outdated_by(id, owner, area)
            {
                self.send_back(id, owner, affected, results);
            }
        }
    }

    /// Has `id` run again, which rests on something that `cause` changed, and all that
    /// rests on `id`.
    fn send_back(
        &mut self,
        id: FormulaId,
        cause: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        self.send_all_back(vec![(id, cause)], affected, results);
    }

    /// Those that use a result of `formulas`, or a cell that one of them filled, each with
    /// the one that it uses.
    pub(super) fn users_of(
        &self,
        formulas: &[FormulaId],
        spill_pass: &mut SpillPass,
    ) -> Vec<(FormulaId, FormulaId)> {
        let mut users = Vec::new();
        for &id in formulas {
            let own = self.formula_slots.location(id);
            let readers = self.readers_of(own.as_slice(), spill_pass).into_iter();
            let all = readers.chain(spill_pass.waits.waiting_for(id));
            users.extend(all.map(|user| (user, id)));

            // One that names another cell of the spill is asked once whether it reads it.
            let Some(area) = self.held_cells(id) else {
                continue;
            };
            let mut others = self.readers_of(&cells_in(&[area]), spill_pass);
            others.retain(|&reader| {
                reader != id && spill_pass.waits.is_outdated_by(reader, id, area)
            });
            users.extend(others.into_iter().map(|user| (user, id)));
        }
        users
    }

    /// Has each formula of `sent` run again that has a result, because of the spill or
    /// group beside it, and all that rests on it. This is the only way back for a result.
    pub(super) fn send_all_back(
        &mut self,
        mut sent: Vec<(FormulaId, FormulaId)>,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) {
        while let Some((id, cause)) = sent.pop() {
            if self.has_used(id, affected, results) {
                sent.append(&mut self.send_one_back(id, cause, affected, results));
            }
        }
    }

    /// Has `id` run again because of `cause`, and returns those that used its result, each
    /// with what has it run again. A group starts again as a whole when the change came
    /// from outside.
    fn send_one_back(
        &mut self,
        id: FormulaId,
        cause: FormulaId,
        affected: &mut FormulaWork,
        results: &mut FormulaResults,
    ) -> Vec<(FormulaId, FormulaId)> {
        let own_group = results.spill_pass().waits.group_of(id);
        self.join_pass(id, affected, results);
        let spill_pass = results.spill_pass();
        let is_source = own_group.is_some() || spill_pass.spills.ids.contains(id);
        let waits = &mut spill_pass.waits;
        let is_swept = own_group.is_some() && waits.swept == own_group;
        if is_swept || waits.are_together(id, cause) {
            let formulas = self.members_again(id, cause, is_swept, waits);
            for &member in &formulas {
                self.take_back(member, affected, results);
            }
            return self.users_of(&formulas, results.spill_pass());
        }

        let mut group = own_group;
        if is_source && waits.has_groups() {
            let circle = waits.note_sent(id, cause);
            if !circle.is_empty() {
                group = Some(waits.join(&circle).0);
            }
        }
        if let Some(whole) = group {
            let members = self.start_group_again(whole, affected, results);
            return self.users_of(&members, results.spill_pass());
        }
        self.take_back(id, affected, results);
        let users = self.users_of(&[id], results.spill_pass()).into_iter();
        // What only passes a value on isn't a cause.
        let next = if is_source { id } else { cause };
        users.map(|(user, _)| (user, next)).collect()
    }

    /// What runs again when `cause` changed what `id` of the same group read: `id`, or all
    /// formulas of its loop. None while that loop is swept, or if `cause` is in it.
    fn members_again(
        &mut self,
        id: FormulaId,
        cause: FormulaId,
        is_swept: bool,
        waits: &mut Waits,
    ) -> Vec<FormulaId> {
        if !waits.is_fixed(id) {
            return vec![id];
        }
        if is_swept {
            return Vec::new();
        }
        let opened = waits.open_loop(id, cause);
        if !opened.is_empty() {
            self.circular.take_spill_loop_of(id);
        }
        opened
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

        // The index lists them in the order in which they were typed, and the same
        // sheet has to show the same, however it came about.
        if readers.len() > 1 {
            sort_by_key96(&mut readers, |&id| self.key_of(id));
            readers.dedup();
        }
        readers
    }

    /// Whether the result of `id` may rest on what its cells held. One that has yet
    /// to run reads them as they are then.
    fn has_used(&self, id: FormulaId, affected: &FormulaWork, results: &FormulaResults) -> bool {
        (results.has(id) || !affected.contains(id)) && !results.visiting.contains(id)
    }

    /// Sorts formulas by their cells.
    pub(super) fn key_of(&self, id: FormulaId) -> u128 {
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

/// The cells of `areas`, row by row.
pub(super) fn cells_in(areas: &[CellRange]) -> Vec<AbsCellKey> {
    let mut cells = Vec::new();
    for area in areas {
        for row in area.row_start..=area.row_end {
            let columns = area.col_start..=area.col_end;
            cells.extend(columns.map(|column| AbsCellKey::from_local(area.sheet, (row, column))));
        }
    }
    cells
}
