//! What follows when a spill settles.
//!
//! The pass ends: a spill runs again only when another one changed a cell it
//! read, and spills that keep changing each other form a loop, which waits for
//! [`CellStore::decide_loop`]. Each decision ends one loop for the pass.

use super::pending_spills::SpillNode;
use super::phases::Phase;
use super::spill_walk::{PassState, SpillOrder};
use crate::eval::{
    cells_bounds, collect_spill_readers, ranges_intersect, RunRecords, SpillChange, SpillReaders,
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

pub(super) struct OpenLoop {
    pub(super) spill: SpillNode,
    /// Not yet seen by the readers.
    pub(super) cells: Vec<CellKey>,
}

impl SpillOrder {
    pub(super) fn take_open_loop(&mut self, spill: FormulaId) -> Vec<CellKey> {
        self.open_loops
            .iter()
            .position(|open| open.spill.id == spill)
            .map(|position| self.open_loops.swap_remove(position).cells)
            .unwrap_or_default()
    }
}

impl CellStore {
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

    /// Returns whether every cell the spill holds reached its readers.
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
        if readers.closes_loop && !order.phases.is_finished(spill.id) {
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
            if order.phases.is_finished(id) {
                continue;
            }
            pass.affected.insert(id);
            order.make_due(id, self.spill_node(id));
        }
    }

    /// The formulas behind `anchor` and `cells` that a change makes a difference to.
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
            order.ignores_changes(id, pass)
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
            order.make_due(id, self.spill_node(id));
        }
        for id in waiting {
            order.may_change(id, self.spill_node(id));
        }
        order.restart_reads();
        if !joined.is_empty() {
            self.seed_joined_formulas(&joined, pass, order);
        }
    }

    /// The depth walk that began the pass did not see the formulas that `joined`
    /// it, nor the circular references among them.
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
            order.phases.set(id, Phase::Refused(error));
        }
    }
}
