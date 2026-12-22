//! What follows when a spill settles: its changed cells reach their readers,
//! and those that ran without them run again.
//!
//! The pass ends. A spill runs again only when another spill changed a cell
//! it read, directly or not. Spills that keep changing each other form a loop
//! through their cells; the walk from the last one to settle comes back to
//! it, and it does not run again until [`CellStore::decide_loop`] looks at the
//! loop. Each loop decided ends at a formula that runs no more in the pass,
//! or iterates as often as the workbook allows.

use super::pending_spills::SpillNode;
use super::spill_walk::{PassState, SpillOrder};
use crate::eval::{
    cells_bounds, collect_spill_readers, ranges_intersect, RunRecords, SpillChange, SpillReaders,
};
use crate::formula_slots::{FormulaId, FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

/// What a run changed on the sheet.
pub(super) struct SpillOutcome {
    /// The range it held before, when it holds another one now or none.
    pub(super) released: Option<SpillRange>,
    pub(super) resized: bool,
    /// Whether the anchor shows another value than a formula of this pass
    /// can have read.
    pub(super) value_changed: bool,
    /// Whether a cell moved by more than iterative calculation allows; always
    /// `false` while that is off and the size holds.
    pub(super) moved: bool,
    /// The cells besides the anchor whose value changed.
    pub(super) cells: Vec<CellKey>,
}

/// A spill whose changed cells lead back to it.
pub(super) struct OpenLoop {
    pub(super) spill: SpillNode,
    /// The changed cells that its readers have not seen.
    pub(super) cells: Vec<CellKey>,
}

impl SpillOrder {
    /// The changed cells of `spill` that its readers have not seen, because
    /// they lead back to it. A new run of the spill delivers them.
    pub(super) fn take_open_loop(&mut self, spill: FormulaId) -> Vec<CellKey> {
        self.open_loops
            .iter()
            .position(|open| open.spill.id == spill)
            .map(|position| self.open_loops.swap_remove(position).cells)
            .unwrap_or_default()
    }
}

impl CellStore {
    /// Records what a run of `spill` changed on its sheet, and offers the
    /// spills that can fill their cells now.
    pub(super) fn publish_spill(
        &mut self,
        spill: SpillNode,
        outcome: &SpillOutcome,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        // A one-cell spill releases only its anchor, which keeps its formula.
        let released = outcome.released.filter(|range| !range.is_anchor_only());
        if let Some(range) = released {
            self.offer_blocked_spills(spill.anchor, range, pass, order);
        }
        if !outcome.cells.is_empty() {
            let sheet = spill.anchor.sheet;
            self.record_recalculated_cells(sheet, &outcome.cells);
            let dirty = outcome.cells.iter().copied();
            self.sheets[sheet].formulas.mark_cells_dirty(dirty);
            order.changed_sheets.insert(sheet);
        }
    }

    /// Lets the readers of the cells that a run of `spill` changed follow.
    /// Returns whether they are the readers of every cell it holds.
    pub(super) fn follow_spill(
        &mut self,
        spill: SpillNode,
        outcome: SpillOutcome,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) -> bool {
        let SpillOutcome {
            resized,
            value_changed,
            cells,
            ..
        } = outcome;
        let held = self.sheets[spill.anchor.sheet]
            .spill
            .installed(spill.anchor.local());
        let has_seen_all = held.is_none_or(|range| {
            cells.iter().filter(|&&cell| range.contains(cell)).count() + 1 >= range.cells()
        });
        if !resized && !value_changed && cells.is_empty() {
            return has_seen_all;
        }
        let readers = self.spill_readers(spill.id, spill.anchor, &cells, pass, order);
        if readers.closes_loop && !order.finished.contains(spill.id) {
            order.open_loops.push(OpenLoop { spill, cells });
            return true;
        }
        // Only a formula that ran can have left the sum of a range, and it is
        // among the readers.
        if readers.changed.iter().any(|&id| pass.results.has(id)) {
            self.forget_changed_ranges(spill.anchor.sheet, &cells, pass.results);
        }
        self.run_again(readers, pass, order);
        has_seen_all
    }

    /// Spills blocked by the cells of `released` can fill theirs now.
    fn offer_blocked_spills(
        &self,
        anchor: AbsCellKey,
        released: SpillRange,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let blocked = self.sheets[anchor.sheet]
            .spill
            .anchors_colliding_with(anchor.local(), released);
        for other in blocked {
            let other_anchor = AbsCellKey::from_local(anchor.sheet, other);
            let Some(id) = self.formula_id(other_anchor) else {
                continue;
            };
            if order.finished.contains(id) {
                continue;
            }
            pass.affected.insert(id);
            order.ran.remove(id);
            if let Some(blocked_spill) = self.spill_node(id) {
                order.offer(blocked_spill);
            }
        }
    }

    /// The formulas that `cells` of the formula at `anchor` reach and that do
    /// not run after it in any case.
    pub(super) fn spill_readers(
        &self,
        id: FormulaId,
        anchor: AbsCellKey,
        cells: &[CellKey],
        pass: &PassState<'_>,
        order: &SpillOrder,
    ) -> SpillReaders {
        let Some(runs) = pass.results.runs.as_deref() else {
            return SpillReaders::default();
        };
        self.readers_of(id, anchor, cells, runs, |id| {
            order.still_runs(id, pass) || order.finished.contains(id)
        })
    }

    pub(super) fn readers_of(
        &self,
        id: FormulaId,
        anchor: AbsCellKey,
        cells: &[CellKey],
        runs: &RunRecords,
        stops: impl Fn(FormulaId) -> bool,
    ) -> SpillReaders {
        let Some(inputs) = self.walk_inputs() else {
            return SpillReaders::default();
        };
        let change = SpillChange {
            spill: id,
            anchor,
            cells,
            runs,
        };
        collect_spill_readers(inputs, &change, stops)
    }

    /// Drops the sums and lookups the pass kept of ranges that hold a changed
    /// cell.
    pub(super) fn forget_changed_ranges(
        &self,
        sheet: SheetHandle,
        cells: &[CellKey],
        results: &mut FormulaResults,
    ) {
        let (Some(bounds), Some(index)) = (cells_bounds(sheet, cells), self.graph.index()) else {
            return;
        };
        results.forget_shared_ranges(|group| {
            index
                .group_range(group)
                .is_some_and(|range| ranges_intersect(range, bounds))
        });
    }

    /// Puts formulas that a spill's cells reach back into the order.
    pub(super) fn run_again(
        &mut self,
        readers: SpillReaders,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let SpillReaders {
            changed, waiting, ..
        } = readers;
        if changed.is_empty() && waiting.is_empty() {
            return;
        }
        let mut joined = FormulaWork::default();
        for id in changed {
            if pass.affected.insert(id) {
                joined.insert(id);
            }
            pass.results.unsettle(id);
            if let Some(spill) = self.spill_node(id) {
                order.ran.remove(id);
                order.offer(spill);
            }
        }
        for id in waiting {
            match self.spill_node(id) {
                Some(spill) => {
                    if !order.pending.contains(id) {
                        order.ran.insert(id);
                    }
                    order.offer(spill);
                }
                None => order.wait_for_change(id),
            }
        }
        order.restart_reads();
        if !joined.is_empty() {
            self.seed_joined_formulas(&joined, pass, order);
        }
    }

    /// Gives the circular references among formulas that `joined` the pass
    /// their result: the depth walk that began the pass did not see them.
    fn seed_joined_formulas(
        &mut self,
        joined: &FormulaWork,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let Some(index) = self.graph.index() else {
            return;
        };
        let additional = self.iteration.is_some();
        self.seed_depth_errors(index, joined, pass.affected, pass.results, additional);
        self.refuse_seeded_spills(pass.results, order);
        self.flush_seeded(pass.results);
    }

    /// Keeps the errors the depth walk found for spilling formulas: they
    /// stand in place of an array.
    pub(super) fn refuse_seeded_spills(&self, results: &FormulaResults, order: &mut SpillOrder) {
        // Iteration can still settle the circular formulas they read.
        if self.iteration.is_some() {
            return;
        }
        let spills = results.seeded.iter().filter(|&&(id, _)| {
            self.formula_slots
                .get(id)
                .is_some_and(FormulaEntry::produces_array)
        });
        for &(id, error) in spills {
            order.refuse(id, error);
        }
    }
}
