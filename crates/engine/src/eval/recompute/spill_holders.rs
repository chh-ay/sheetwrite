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
use crate::formula_slots::{FormulaBits, FormulaMap};
use crate::spill::SpillState;
use crate::types::CellKey;

/// What decided, before the pass changed it, which spill holds a cell.
#[derive(Default)]
pub(super) struct HeldBefore {
    /// The range each resized spill had before an own edit, `None` for a new one.
    resized: FormulaMap<Option<SpillRange>>,
    /// The marked spills, read when a spill first wants another's cells.
    marked: Option<FormulaBits>,
}

/// Adds the spills to `needed` that hold cells of `blocked` and come after it.
fn need_later_holders(data: &SheetData, blocked: SpillRange, needed: &mut FormulaBits) {
    let holders = data.spill.holders_over(blocked.rect());
    let later = holders
        .into_iter()
        .filter(|&anchor| anchor > blocked.anchor);
    // A pivot table's output has no formula, and needs no mark.
    for id in later.filter_map(|anchor| data.formulas.id(anchor)) {
        needed.insert(id);
    }
}

/// What is missing so that everyone sees the same spills.
#[derive(Clone, Copy, Debug)]
pub enum SpillHolderChange {
    Mark(AbsCellKey),
    RemoveMark(AbsCellKey),
}

impl CellStore {
    /// [`Self::commit_sources`] for a new edit made here, not one that comes from
    /// someone else, is undone, redone or loaded: spills keep the cells they hold.
    pub fn commit_own_edit(&mut self) -> i32 {
        let rects = self.keeping_spill_holders(Self::commit_sources);
        if self.knows_all_spills() {
            self.spill_holder_changes = self.missing_spill_holder_changes();
        }

        rects
    }

    /// Spills keep the cells they hold while this calculates.
    pub(crate) fn keeping_spill_holders<T>(&mut self, calculate: impl FnOnce(&mut Self) -> T) -> T {
        self.keeps_spill_holders = self.knows_all_spills();
        let calculated = calculate(self);
        self.keeps_spill_holders = false;
        calculated
    }

    /// With cells missing, a spill can look smaller than it is.
    pub(crate) fn knows_all_spills(&self) -> bool {
        self.sheets.iter().all(|data| data.cells.is_fully_loaded())
    }

    /// What the last own edit has to change so that everyone sees its spills.
    #[must_use]
    pub fn take_spill_holder_changes(&mut self) -> Vec<SpillHolderChange> {
        std::mem::take(&mut self.spill_holder_changes)
    }

    /// A spill needs a mark when it holds cells that an earlier one wants.
    pub(crate) fn missing_spill_holder_changes(&self) -> Vec<SpillHolderChange> {
        // Every own edit asks, and few workbooks have either.
        let has_blocked = |data: &SheetData| data.spill.blocked_ranges().next().is_some();
        if !self.has_spill_holders() && !self.sheets.iter().any(has_blocked) {
            return Vec::new();
        }

        let (marked, without_formula) = self.spill_holders();
        let mut needed = FormulaBits::default();
        for data in &self.sheets {
            for blocked in data.spill.blocked_ranges() {
                need_later_holders(data, blocked, &mut needed);
            }
        }

        let only_in = |ids: &FormulaBits, others: &FormulaBits| -> Vec<AbsCellKey> {
            let missing = ids.ids().filter(|&id| !others.contains(id));
            missing
                .filter_map(|id| self.formula_slots.location(id))
                .collect()
        };
        let unmarked = only_in(&needed, &marked).into_iter();
        let not_needed = only_in(&marked, &needed).into_iter();

        unmarked
            .map(SpillHolderChange::Mark)
            .chain(
                not_needed
                    .chain(without_formula)
                    .map(SpillHolderChange::RemoveMark),
            )
            .collect()
    }

    /// Clears the spills that are in the way of the `range` that the formula of `key`
    /// spills over, when nothing else is and each of them has to give way.
    pub(super) fn make_room(
        &mut self,
        key: AbsCellKey,
        range: SpillRange,
        spill_pass: &mut SpillPass,
    ) {
        let data = &self.sheets[key.sheet];
        if !data.spill.owns_any_of(range)
            || !SpillState::is_blocked_by_spills_only(range, &data.cells, &data.formulas)
        {
            return;
        }

        let marked = spill_pass
            .held_before
            .marked
            .take()
            .unwrap_or_else(|| self.spill_holders().0);
        let rank = |anchor: CellKey| {
            let id = data.formulas.id(anchor)?;
            Some((!marked.contains(id), anchor))
        };
        let own = rank(key.local());
        let holders = data.spill.holders_over(range.rect());
        let held_before = &spill_pass.held_before;
        let all_give_way = holders.iter().all(|&anchor| {
            // A pivot table's output has no formula, and gives way to no spill.
            let Some(holder) = rank(anchor) else {
                return false;
            };
            if self.keeps_spill_holders {
                if held_before.met(anchor, range, data) {
                    return false;
                }
                if held_before.lost(key.local(), range, anchor, data) {
                    return true;
                }
            }
            own < Some(holder)
        });
        spill_pass.held_before.marked = Some(marked);
        if !all_give_way {
            return;
        }

        for anchor in holders {
            // The formula of `key` ran before the change too, and its result is
            // the next one written.
            let holder = AbsCellKey::from_local(key.sheet, anchor);
            self.clear_spill(holder, spill_pass);
            self.run_spills_again(key, vec![anchor], spill_pass);
        }
    }

    /// Clears the spill of `holder`, and has the readers of its cells and every spill
    /// it blocked run again.
    pub(super) fn clear_spill(&mut self, holder: AbsCellKey, spill_pass: &mut SpillPass) {
        let anchor = holder.local();
        let data = &mut self.sheets[holder.sheet];
        let Some(range) = data.spill.installed(anchor) else {
            return;
        };
        let waiting = data.spill.anchors_colliding_with(anchor, range);
        let cleared = data.spill.clear(anchor, &mut data.cells);
        self.run_spills_again(holder, waiting, spill_pass);
        self.note_resize(holder, Some(range), spill_pass);
        self.note_spill_change(holder, cleared, spill_pass);
    }

    /// Keeps the range `anchor` had before the pass, when its spill first changes.
    pub(super) fn note_resize(
        &self,
        anchor: AbsCellKey,
        before: Option<SpillRange>,
        spill_pass: &mut SpillPass,
    ) {
        if let Some(id) = self.formula_id(anchor) {
            spill_pass.held_before.resized.get_or_insert(id, before);
        }
    }
}

impl HeldBefore {
    /// Whether the spill of `anchor` held one of the cells `wanted` before the pass.
    fn met(&self, anchor: CellKey, wanted: SpillRange, data: &SheetData) -> bool {
        let Some(range) = data.spill.attempt(anchor) else {
            return false;
        };
        let resized = data.formulas.id(anchor).and_then(|id| self.resized.get(id));
        let before = resized.copied().unwrap_or(Some(range));
        before.is_some_and(|before| share_a_cell([before, range, wanted]))
    }

    /// Whether the spill of `anchor` held before the pass one of the cells `wanted` that
    /// the spill of `holder` has now.
    fn lost(&self, anchor: CellKey, wanted: SpillRange, holder: CellKey, data: &SheetData) -> bool {
        let id = data.formulas.id(anchor);
        let before = id.and_then(|id| self.resized.get(id)).copied().flatten();
        let now = data.spill.attempt(holder);
        before
            .zip(now)
            .is_some_and(|(before, now)| share_a_cell([before, now, wanted]))
    }
}

/// Where all three meet, they share the cell that the last of them starts at.
fn share_a_cell(ranges: [SpillRange; 3]) -> bool {
    let first = ranges.iter().fold((0, 0), |(row, column), range| {
        (range.anchor.0.max(row), range.anchor.1.max(column))
    });
    ranges.iter().all(|range| range.contains(first))
}
