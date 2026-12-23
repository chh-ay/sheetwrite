//! Which of two spills that want one cell holds it.
//!
//! In Excel the spill that holds the cells keeps them, also after the workbook
//! was saved and opened again. What ran first is not part of a workbook, so the
//! workbook stores it: a [`SpillHolder`](sheetwrite_document::SpillHolder) marks a
//! holder that would otherwise lose the cells. Everyone with the same formulas and
//! marks then sees the same spills, whatever their engine calculated before.
//!
//! A marked spill comes before an unmarked one, and else the one that starts
//! first in the sheet. A spill that only later ones block takes their cells.
//! An own edit differs in one way: a spill that held the contested cells before
//! it keeps them, and the edit then brings the mark that makes this so for all.

use super::*;

/// Adds the spills to `needed` that hold cells of `blocked` and come after it.
fn need_later_holders(data: &SheetData, blocked: SpillRange, needed: &mut FormulaBits) {
    let holders = data.spill.complete_over(blocked.rect());
    let later = holders
        .into_iter()
        .filter(|&anchor| anchor > blocked.anchor);
    // A pivot table's output has no formula, and needs no mark.
    for id in later.filter_map(|anchor| data.formulas.id(anchor)) {
        needed.insert(id);
    }
}

/// Out of line, so its callers share one copy.
#[inline(never)]
fn push_change(changes: &mut Vec<u32>, holder: Option<AbsCellKey>, holds: u32) {
    if let Some(key) = holder {
        changes.extend_from_slice(&[key.sheet.raw(), key.row, key.column, holds]);
    }
}

impl CellStore {
    /// [`Self::commit_sources`] for a new edit made here, not one that comes from
    /// someone else, is undone, redone or loaded: spills keep the cells they hold.
    pub fn commit_own_edit(&mut self) -> i32 {
        // With cells missing, a spill can look smaller than it is.
        self.keeps_spill_holders = self.sheets.iter().all(|data| data.cells.is_fully_loaded());
        let rects = self.commit_sources();
        if std::mem::take(&mut self.keeps_spill_holders) {
            self.spill_holder_changes = self.missing_spill_holder_changes();
        }

        rects
    }

    /// The marks that the last own edit has to set or remove so that everyone sees
    /// its spills, four numbers each: sheet, row, column, and 1 to set it or 0.
    pub fn take_spill_holder_changes(&mut self) -> Option<Vec<u32>> {
        let changes = std::mem::take(&mut self.spill_holder_changes);
        (!changes.is_empty()).then_some(changes)
    }

    /// A spill needs a mark when it holds cells that an earlier one wants.
    fn missing_spill_holder_changes(&self) -> Vec<u32> {
        let (marked, without_formula) = self.spill_holders();
        let mut needed = FormulaBits::default();
        for data in &self.sheets {
            for blocked in data.spill.blocked_ranges() {
                need_later_holders(data, blocked, &mut needed);
            }
        }

        let mut changes = Vec::new();
        for (ids, others, holds) in [(&needed, &marked, 1), (&marked, &needed, 0)] {
            for id in ids.ids().filter(|&id| !others.contains(id)) {
                push_change(&mut changes, self.formula_slots.location(id), holds);
            }
        }
        for key in without_formula {
            push_change(&mut changes, Some(key), 0);
        }
        changes
    }

    /// Clears the spills that are in the way of the `matrix` that the formula of `key`
    /// spills, when nothing else is and each of them has to give way.
    #[inline(always)]
    pub(super) fn make_room(
        &mut self,
        key: AbsCellKey,
        matrix: &EvalMatrix,
        affected: &mut FormulaWork,
        settle: &mut SpillSettle,
    ) {
        let wanted = SpillRange::new(key.local(), matrix.rows, matrix.columns);
        let spill = &self.sheets[key.sheet].spill;
        if let Some(range) = wanted.filter(|&cells| spill.owns_any_of(cells)) {
            self.evict_later_spills(key, range, affected, settle);
        }
    }

    #[inline(never)]
    fn evict_later_spills(
        &mut self,
        key: AbsCellKey,
        range: SpillRange,
        affected: &mut FormulaWork,
        settle: &mut SpillSettle,
    ) {
        let data = &self.sheets[key.sheet];
        if self.spill_meets_table(key.sheet, range)
            || !data
                .spill
                .is_blocked_by_spills_only(range, &data.cells, &data.formulas)
        {
            return;
        }

        let marked = settle
            .marked
            .take()
            .unwrap_or_else(|| self.spill_holders().0);
        let rank = |anchor: CellKey| {
            let id = data.formulas.id(anchor)?;
            Some((!marked.contains(id), anchor))
        };
        let own = rank(key.local());
        let holders = data.spill.complete_over(range.rect());
        let all_give_way = holders.iter().all(|&anchor| {
            // A pivot table's output has no formula, and gives way to no spill.
            rank(anchor).is_some_and(|holder| own < Some(holder))
                && !(self.keeps_spill_holders && settle.held_before(key.sheet, anchor, range, data))
        });
        settle.marked = Some(marked);
        if !all_give_way {
            return;
        }

        for anchor in holders {
            self.evict_spill(key, anchor, affected, settle);
        }
    }

    /// Clears the spill of `holder` for the one of `key`, and has it and every spill
    /// it blocked run again.
    fn evict_spill(
        &mut self,
        key: AbsCellKey,
        holder: CellKey,
        affected: &mut FormulaWork,
        settle: &mut SpillSettle,
    ) {
        let data = &mut self.sheets[key.sheet];
        let Some(range) = data.spill.attempt(holder) else {
            return;
        };
        let mut waiting = data.spill.anchors_colliding_with(holder, range);
        waiting.retain(|&anchor| anchor != key.local());
        waiting.push(holder);
        let cleared = data.spill.clear(holder, &mut data.cells);

        self.run_again(key.sheet, waiting, affected, settle);
        settle.note_resize(AbsCellKey::from_local(key.sheet, holder), Some(range));
        self.note_spill_change(key.sheet, cleared, Some(holder), settle);
    }
}

impl SpillSettle {
    /// Keeps the range `anchor` had before the pass, when its spill first changes.
    pub(super) fn note_resize(&mut self, anchor: AbsCellKey, before: Option<SpillRange>) {
        let place = self.ranges_before.len();
        if *self.resized.entry(anchor).or_insert(place) == place {
            self.ranges_before.push(before);
        }
    }

    /// Whether the spill of `anchor` held one of the cells `wanted` before the pass.
    fn held_before(
        &self,
        sheet: SheetHandle,
        anchor: CellKey,
        wanted: SpillRange,
        data: &SheetData,
    ) -> bool {
        let Some(range) = data.spill.attempt(anchor) else {
            return false;
        };
        let resized = self.resized.get(&AbsCellKey::from_local(sheet, anchor));
        let Some(before) = resized.map_or(Some(range), |&place| self.ranges_before[place]) else {
            return false;
        };

        // Where all three meet, they share the cell that the last of them starts at.
        let ranges = [before, range, wanted];
        let first = ranges.iter().fold((0, 0), |(row, column), range| {
            (range.anchor.0.max(row), range.anchor.1.max(column))
        });
        ranges.iter().all(|range| range.contains(first))
    }
}
