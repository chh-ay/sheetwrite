//! What follows when a spill settles. Its changed cells reach their readers,
//! those that ran without them run again, and a spill that reaches itself is
//! a circular reference.
//!
//! The pass ends. A spill runs again only when another spill changed a cell
//! it read, directly or not. Spills that keep changing each other form a loop
//! through their cells; the walk from the last one to settle comes back to
//! it, and it does not run again until [`CellStore::decide_loop`] looks at the
//! loop. That happens once nothing else is pending, so on the final sizes: a
//! real loop is refused for the rest of the pass, and each refusal leaves one
//! spill less that can run.

use super::pending_spills::SpillNode;
use super::spill_walk::{PassState, SpillOrder};
use crate::eval::{
    cells_bounds, collect_spill_readers, ranges_intersect, SpillChange, SpillReaders,
};
use crate::formula_slots::{FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellKey, FormulaEntry, FormulaError};

/// What a run changed on the sheet.
pub(super) struct SpillOutcome {
    /// The range it held before, when it holds another one now or none.
    pub(super) released: Option<SpillRange>,
    pub(super) resized: bool,
    /// Whether the anchor shows another value than a formula of this pass
    /// can have read.
    pub(super) value_changed: bool,
    /// The cells besides the anchor whose value changed.
    pub(super) cells: Vec<CellKey>,
}

/// A spill whose changed cells lead back to it.
pub(super) struct OpenLoop {
    pub(super) spill: SpillNode,
    cells: Vec<CellKey>,
}

impl CellStore {
    /// Offers the spills that `outcome` lets fill their cells, and lets the
    /// readers of the changed cells follow.
    pub(super) fn follow_spill(
        &mut self,
        spill: SpillNode,
        outcome: SpillOutcome,
        pass: &mut PassState<'_>,
        order: &mut SpillOrder,
    ) {
        let SpillOutcome {
            released,
            resized,
            value_changed,
            cells,
        } = outcome;
        // A one-cell spill releases only its anchor, which keeps its formula.
        if let Some(range) = released.filter(|range| !range.is_anchor_only()) {
            self.offer_blocked_spills(spill.anchor, range, pass, order);
        }
        if !resized && !value_changed && cells.is_empty() {
            return;
        }
        if !cells.is_empty() {
            let sheet = spill.anchor.sheet;
            self.record_recalculated_cells(sheet, &cells);
            let dirty = cells.iter().copied();
            self.sheets[sheet].formulas.mark_cells_dirty(dirty);
            order.changed_sheets.insert(sheet);
        }

        let readers = self.spill_readers(spill, &cells, pass, order);
        if readers.closes_loop && !order.refused.contains_key(&spill.id) {
            order.open_loops.push(OpenLoop { spill, cells });
            return;
        }
        self.forget_changed_ranges(spill.anchor.sheet, &cells, &readers, pass);
        self.run_again(readers, pass, order);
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
            if order.refused.contains_key(&id) {
                continue;
            }
            pass.affected.insert(id);
            order.ran.remove(id);
            order.pending.offer(self.spill_node(id));
        }
    }

    /// The formulas that `cells` of `spill` reach and that do not run after it
    /// in any case.
    fn spill_readers(
        &self,
        spill: SpillNode,
        cells: &[CellKey],
        pass: &PassState<'_>,
        order: &SpillOrder,
    ) -> SpillReaders {
        let (Some(inputs), Some(runs)) = (self.walk_inputs(), pass.results.runs.as_deref()) else {
            return SpillReaders::default();
        };
        let change = SpillChange {
            spill: spill.id,
            anchor: spill.anchor,
            cells,
            runs,
        };
        collect_spill_readers(inputs, &change, |id| {
            order.still_runs(id, pass) || order.refused.contains_key(&id)
        })
    }

    /// Drops the sums and lookups the pass kept of ranges that hold a changed
    /// cell. Only a formula that ran can have left one, and it is among the
    /// readers.
    fn forget_changed_ranges(
        &self,
        sheet: SheetHandle,
        cells: &[CellKey],
        readers: &SpillReaders,
        pass: &mut PassState<'_>,
    ) {
        let has_run = readers.changed.iter().any(|&id| pass.results.has(id));
        let (true, Some(bounds), Some(index)) =
            (has_run, cells_bounds(sheet, cells), self.graph.index())
        else {
            return;
        };
        pass.results.forget_shared_ranges(|group| {
            index
                .group_range(group)
                .is_some_and(|range| ranges_intersect(range, bounds))
        });
    }

    /// Puts formulas that a spill's cells reach back into the order.
    fn run_again(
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
                order.pending.offer([spill]);
            }
        }
        for id in waiting {
            match self.spill_node(id) {
                Some(spill) => {
                    if !order.pending.contains(id) {
                        order.ran.insert(id);
                    }
                    order.pending.offer([spill]);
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
        order.refused.extend(spills.copied());
    }

    /// Decides one spill whose cells lead back to it, once nothing is pending.
    /// When they still do, every spill in the loop is refused: it shows a
    /// circular reference and gives its cells back. Otherwise the readers left
    /// aside when it settled run again. Returns `false` when no loop is open.
    pub(super) fn decide_loop(&mut self, pass: &mut PassState<'_>, order: &mut SpillOrder) -> bool {
        let first = order
            .open_loops
            .iter()
            .enumerate()
            .min_by_key(|(_, open)| {
                let AbsCellKey { sheet, row, column } = open.spill.anchor;
                (sheet, row, column)
            })
            .map(|(position, _)| position);
        let Some(position) = first else {
            return false;
        };
        let OpenLoop { spill, cells } = order.open_loops.swap_remove(position);
        // Its size and values are not known yet, so neither is the loop.
        if self.waits_for_data(spill.anchor) {
            return true;
        }

        let members = self.spills_in_loop(spill, pass, order);
        if members.is_empty() {
            let mut readers = self.spill_readers(spill, &cells, pass, order);
            if readers.closes_loop {
                readers.changed.push(spill.id);
            }
            self.forget_changed_ranges(spill.anchor.sheet, &cells, &readers, pass);
            self.run_again(readers, pass, order);
            return true;
        }
        for member in members {
            order.refused.insert(member.id, FormulaError::Circular);
            order.open_loops.retain(|open| open.spill.id != member.id);
            pass.affected.insert(member.id);
            pass.results.unsettle(member.id);
            order.ran.remove(member.id);
            order.pending.offer([member]);
        }
        true
    }

    /// The spills of the loop that `spill` is in, itself included; empty when
    /// the cells it holds do not lead back to it.
    fn spills_in_loop(
        &self,
        spill: SpillNode,
        pass: &PassState<'_>,
        order: &SpillOrder,
    ) -> Vec<SpillNode> {
        let reached = self.held_readers(spill, pass, order);
        if !reached.closes_loop {
            return Vec::new();
        }
        let mut members = vec![spill];
        for id in reached.changed.into_iter().chain(reached.waiting) {
            let Some(other) = self.spill_node(id) else {
                continue;
            };
            let behind = self.held_readers(other, pass, order);
            if behind.changed.contains(&spill.id) || behind.waiting.contains(&spill.id) {
                members.push(other);
            }
        }
        members
    }

    /// The formulas that the anchor and the held cells of `spill` reach.
    fn held_readers(
        &self,
        spill: SpillNode,
        pass: &PassState<'_>,
        order: &SpillOrder,
    ) -> SpillReaders {
        let anchor = spill.anchor.local();
        let held = self.sheets[spill.anchor.sheet]
            .spill
            .installed(anchor)
            .into_iter()
            .flat_map(SpillRange::cell_keys)
            .filter(|&cell| cell != anchor)
            .collect::<Vec<_>>();
        self.spill_readers(spill, &held, pass, order)
    }
}
