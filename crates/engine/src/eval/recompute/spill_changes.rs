//! What follows when a spill settles.
//!
//! The pass ends: a spill runs again only when another one changed a cell it
//! read, and spills that keep changing each other form a loop, which waits for
//! [`CellStore::decide_loop`]. Each decision ends one loop for the pass.

use super::pending_spills::SpillNode;
use super::phases::Phase;
use super::spill_walk::SpillPass;
use crate::eval::{
    cells_bounds, collect_spill_readers, ranges_intersect, FormulaCell, RunRecords, SpillReaders,
};
use crate::formula_slots::{FormulaId, FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, FormulaEntry};

pub(super) struct SpillOutcome {
    /// The range it held before, unless it still does.
    pub(super) released: Option<SpillRange>,
    pub(super) resized: bool,
    /// Compared with what a formula of this pass can have read.
    pub(super) value_changed: bool,
    /// By more than iterative calculation allows.
    pub(super) moved: bool,
    /// Changed cells, the anchor aside.
    pub(super) cells: Vec<CellKey>,
}

/// A spill whose changed cells lead back to it.
pub(super) struct OpenLoop {
    pub(super) spill: SpillNode,
    /// Not yet seen by the readers.
    pub(super) cells: Vec<CellKey>,
}

impl SpillPass<'_> {
    pub(super) fn take_open_loop(&mut self, spill: FormulaId) -> Vec<CellKey> {
        self.open_loops
            .iter()
            .position(|open| open.spill.id == spill)
            .map_or_else(Vec::new, |position| {
                self.open_loops.swap_remove(position).cells
            })
    }
}

impl CellStore {
    pub(super) fn publish_spill(
        &mut self,
        spill: SpillNode,
        outcome: &SpillOutcome,
        pass: &mut SpillPass<'_>,
    ) {
        // A one-cell spill releases only its anchor, which keeps its formula.
        let released = outcome.released.filter(|range| !range.is_anchor_only());
        if let Some(range) = released {
            self.offer_blocked_spills(spill.anchor, range, pass);
        }
        self.note_changed_cells(spill.anchor.sheet, &outcome.cells, pass);
    }

    pub(super) fn note_changed_cells(
        &mut self,
        sheet: SheetHandle,
        cells: &[CellKey],
        pass: &mut SpillPass<'_>,
    ) {
        if cells.is_empty() {
            return;
        }
        self.record_recalculated_cells(sheet, cells);
        self.sheets[sheet]
            .formulas
            .mark_cells_dirty(cells.iter().copied());
        pass.note_changed_sheet(sheet);
    }

    /// Returns whether every cell the spill holds reached its readers.
    pub(super) fn follow_spill(
        &mut self,
        spill: SpillNode,
        outcome: SpillOutcome,
        pass: &mut SpillPass<'_>,
    ) -> bool {
        let SpillOutcome {
            resized,
            value_changed,
            cells,
            ..
        } = outcome;
        let installed = self.sheets[spill.anchor.sheet]
            .spill
            .installed(spill.anchor.local());
        let has_seen_all = installed.is_none_or(|range| {
            cells.iter().filter(|&&cell| range.contains(cell)).count() + 1 >= range.cells()
        });
        if !resized && !value_changed && cells.is_empty() {
            return has_seen_all;
        }
        let readers = self.spill_readers(spill.formula(), &cells, pass);
        if readers.closes_loop && !pass.phases.is_finished(spill.id) {
            pass.open_loops.push(OpenLoop { spill, cells });
            return true;
        }
        // Only a formula that ran can have left the sum of a range, and it is
        // among the readers.
        if readers.changed.iter().any(|&id| pass.results.has(id)) {
            self.forget_changed_ranges(spill.anchor.sheet, &cells, pass.results);
        }
        self.run_again(readers, pass);
        has_seen_all
    }

    fn offer_blocked_spills(
        &self,
        anchor: AbsCellKey,
        released: SpillRange,
        pass: &mut SpillPass<'_>,
    ) {
        let blocked = self.sheets[anchor.sheet]
            .spill
            .anchors_colliding_with(anchor.local(), released);
        for other in blocked {
            let Some(id) = self.formula_id(AbsCellKey::from_local(anchor.sheet, other)) else {
                continue;
            };
            if !pass.phases.is_finished(id) {
                pass.affected.insert(id);
                pass.make_due(id, self.spill_node(id));
            }
        }
    }

    /// The formulas behind `formula` and `cells` that a change makes a
    /// difference to.
    pub(super) fn spill_readers(
        &self,
        formula: FormulaCell,
        cells: &[CellKey],
        pass: &SpillPass<'_>,
    ) -> SpillReaders {
        pass.results
            .runs
            .as_deref()
            .map_or_else(SpillReaders::default, |runs| {
                self.readers_of(formula, cells, runs, &|id| pass.ignores_changes(id))
            })
    }

    pub(super) fn readers_of(
        &self,
        formula: FormulaCell,
        cells: &[CellKey],
        runs: &RunRecords,
        stops: &dyn Fn(FormulaId) -> bool,
    ) -> SpillReaders {
        self.walk_inputs()
            .map_or_else(SpillReaders::default, |inputs| {
                collect_spill_readers(inputs, runs, formula, cells, stops)
            })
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
        results.forget_shared_ranges(&|group| {
            index
                .group_range(group)
                .is_some_and(|range| ranges_intersect(range, bounds))
        });
    }

    pub(super) fn run_again(&mut self, readers: SpillReaders, pass: &mut SpillPass<'_>) {
        if readers.changed.is_empty() && readers.waiting.is_empty() {
            return;
        }
        let mut joined = FormulaWork::default();
        for id in readers.changed {
            if pass.affected.insert(id) {
                joined.insert(id);
            }
            pass.results.unsettle(id);
            pass.make_due(id, self.spill_node(id));
        }
        for id in readers.waiting {
            pass.may_change(id, self.spill_node(id));
        }
        pass.restart_reads();
        if joined.is_empty() {
            return;
        }
        // The depth walk that began the pass did not see the formulas that joined
        // it, nor the circular references among them.
        let additional = self.iteration.is_some();
        self.seed_depth_errors(&joined, pass.affected, pass.results, additional);
        self.refuse_seeded_spills(pass);
        self.flush_seeded(pass.results);
    }

    pub(super) fn refuse_seeded_spills(&self, pass: &mut SpillPass<'_>) {
        // Iteration can still settle the circular formulas they read.
        if self.iteration.is_some() {
            return;
        }
        for &(id, error) in &pass.results.seeded {
            if self
                .formula_slots
                .get(id)
                .is_some_and(FormulaEntry::produces_array)
            {
                pass.phases.set(id, Phase::Refused(error));
            }
        }
    }
}
