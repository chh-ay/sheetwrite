//! Brings the pivots up to date after a calculation, again while their output changes a source.

use std::rc::Rc;

use super::refresh::refresh_cache;
use super::shown::note_pivot;
use super::source::SourceRect;
use super::{Pivot, PivotRegistry};
use crate::families::{is_resident, AwaitedModules, Module};
use crate::pivot::LayoutFor;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::model_layout::pivot_layout;
use crate::store::CellStore;
use crate::types::{AbsCellKey, FormulaError};

/// Output that still changes its own source after this many rounds is a circular reference and
/// keeps its last cells.
const MAX_SETTLE_ROUNDS: usize = 32;

#[derive(Clone, Copy)]
pub(super) struct Footprint {
    pub(super) owner: SheetHandle,
    pub(super) source: Option<SourceRect>,
    pub(super) attempt: Option<SpillRange>,
}

/// The source can be its own, or that of a pivot that feeds it, directly or through other pivots.
fn meets_upstream_source(footprints: &[Footprint], index: usize, range: SpillRange) -> bool {
    let owner = footprints[index].owner;
    let mut upstream = vec![index];
    let mut seen = vec![false; footprints.len()];
    seen[index] = true;
    let mut next = 0;
    while let Some(&current) = upstream.get(next) {
        next += 1;
        let Some(source) = footprints[current].source else {
            continue;
        };
        if source.sheet == owner && source.meets(range) {
            return true;
        }
        for (other, footprint) in footprints.iter().enumerate() {
            if !seen[other]
                && footprint.owner == source.sheet
                && footprint
                    .attempt
                    .is_some_and(|attempt| source.meets(attempt))
            {
                seen[other] = true;
                upstream.push(other);
            }
        }
    }

    false
}

impl CellStore {
    /// Works round by round, until nothing changes. Pending changes wait, recorded, while the pivot
    /// family is not resident.
    pub(crate) fn settle_pivots(&mut self) {
        if self.pivots.is_some() && is_resident(Module::Pivot) {
            self.settle_pivots_family();
        }
    }

    /// The `_family` suffix keeps wasm-opt from inlining it back.
    #[inline(never)]
    fn settle_pivots_family(&mut self) {
        self.find_pivots_out_of_date();
        for _ in 0..MAX_SETTLE_ROUNDS {
            let mut changed = self.update_pivots();
            if changed.is_empty() {
                return;
            }
            self.mark_pivot_data_readers_dirty(&mut changed);
            self.add_volatile_sheets(&mut changed);
            self.recompute_formulas(&changed);
        }

        // This is a circular reference: each pivot keeps its last output, as Excel's does after a
        // refresh.
        let pivots = self.pivots.as_deref_mut().into_iter();
        for pivot in pivots.flat_map(PivotRegistry::pivots_mut) {
            // A stale cache rebuilds at the pivot's next source change.
            if pivot.is_waiting() {
                pivot.wait_for_nothing();
                pivot.recent.forget();
                pivot.calculation.cache = None;
            }
        }
    }

    /// A volatile formula can reach changed output through OFFSET or INDIRECT, so it recalculates
    /// too.
    fn add_volatile_sheets(&self, changed: &mut Vec<SheetHandle>) {
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            if data.formulas.has_volatile() && !changed.contains(&sheet) {
                changed.push(sheet);
            }
        }
    }

    /// Adds their sheets to `changed` too. GETPIVOTDATA reads output cells that no reference names,
    /// but its pivot reference is one of its reads, as in Excel, where it is not volatile.
    fn mark_pivot_data_readers_dirty(&mut self, changed: &mut Vec<SheetHandle>) {
        let reads_changed = |sheet: SheetHandle| changed.contains(&sheet);
        let readers: Vec<AbsCellKey> = self
            .formula_slots
            .pivot_readers()
            .filter(|(_, entry)| {
                entry
                    .reads
                    .cells
                    .iter()
                    .any(|cell| reads_changed(cell.sheet))
                    || entry
                        .reads
                        .ranges
                        .iter()
                        .any(|range| reads_changed(range.sheet))
            })
            .map(|(key, _)| key)
            .collect();

        for key in readers {
            let sheet = key.sheet;
            self.sheets[sheet].formulas.mark_cell_dirty(key.local());
            if !changed.contains(&sheet) {
                changed.push(sheet);
            }
        }
    }

    /// Returns the sheets whose cells changed; those cells are marked dirty.
    fn update_pivots(&mut self) -> Vec<SheetHandle> {
        // Every change that needs output work marks a pivot pending, also a structural edit that
        // moves anchors.
        if self.pivots.as_deref().is_none_or(PivotRegistry::is_idle) {
            return Vec::new();
        }
        let Some(mut registry) = self.pivots.take() else {
            return Vec::new();
        };

        registry.refresh_footprints();
        let mut changed = Vec::new();
        let mut index = 0;
        for (&owner, pivots) in &mut registry.sheets {
            let anchor_counts = &mut registry.anchor_counts;
            anchor_counts.clear();
            for pivot in pivots.iter() {
                *anchor_counts.entry(pivot.saved.anchor).or_insert(0) += 1;
            }

            // Dashboard pivots place no output, so their anchors never collide.
            let detached = self.sheets[owner].cells.n_cols() == 0;
            let mut owner_changed = false;
            for pivot in pivots {
                let collided = !detached && anchor_counts[&pivot.saved.anchor] > 1;
                let is_waiting = pivot.is_waiting();
                let notes = registry
                    .before_edit
                    .as_mut()
                    .filter(|_| collided || is_waiting);
                note_pivot(notes, owner, pivot, is_waiting);

                owner_changed |= (collided
                    && self.show_anchor_collision(owner, pivot, &mut registry.footprints[index]))
                    || (!collided
                        && is_waiting
                        && self.update_pivot(owner, pivot, &mut registry.footprints, index));
                index += 1;
            }
            if owner_changed {
                changed.push(owner);
            }
        }

        self.pivots = Some(registry);
        changed
    }

    /// Structural deletion can clamp distinct anchors together: both definitions stay, but neither
    /// installs output. Returns whether the pivot's cells changed.
    fn show_anchor_collision(
        &mut self,
        owner: SheetHandle,
        pivot: &mut Pivot,
        footprint: &mut Footprint,
    ) -> bool {
        pivot.wait_for_nothing();
        pivot.recent.forget();
        pivot.calculation.cache = None;
        footprint.attempt = SpillRange::new(pivot.saved.anchor, 1, 1);
        self.show_pivot_error(owner, pivot, FormulaError::Spill, None)
    }

    /// Keeps which modules it misses, too. Returns whether the pivot's cells changed.
    fn update_pivot(
        &mut self,
        owner: SheetHandle,
        pivot: &mut Pivot,
        footprints: &mut [Footprint],
        index: usize,
    ) -> bool {
        if pivot.calculation.pending.rebuild {
            pivot.calculation.awaited = AwaitedModules::default();
        }

        let (has_changed, asked) =
            AwaitedModules::of(|| self.update_output(owner, pivot, footprints, index));
        pivot.calculation.awaited = pivot.calculation.awaited.and(asked);
        has_changed
    }

    fn update_output(
        &mut self,
        owner: SheetHandle,
        pivot: &mut Pivot,
        footprints: &mut [Footprint],
        index: usize,
    ) -> bool {
        let readmit = pivot.readmit;
        pivot.recent.note(&pivot.calculation.pending);
        let refreshed = refresh_cache(self.model_rows(), &mut pivot.calculation);
        pivot.answers = None;
        pivot.wait_for_nothing();
        footprints[index].source = pivot.calculation.source;
        let changes = match refreshed {
            Ok(changes) => changes,
            Err(error) => {
                footprints[index].attempt = None;
                return self.show_pivot_error(owner, pivot, error, None);
            }
        };

        let Some(cache) = pivot.calculation.cache.as_ref() else {
            return self.show_pivot_error(owner, pivot, FormulaError::Ref, None);
        };
        if let Some(error) = cache.error() {
            footprints[index].attempt = None;
            return self.show_pivot_error(owner, pivot, error, None);
        }

        // Unchanged groups and intact output: write only the changed cells.
        let anchor = pivot.saved.anchor;
        let shown = pivot.calculation.error.is_none() && !readmit;
        let intact = pivot.layout.as_ref().filter(|layout| {
            shown
                && !pivot
                    .calculation
                    .built_from
                    .plan
                    .definition
                    .values
                    .iter()
                    .any(|value| value.measure.is_some())
                && self.sheets[owner].spill.installed(anchor)
                    == SpillRange::new(anchor, layout.rows, layout.columns)
        });
        if let Some(layout) = intact {
            if let Some(offsets) = cache.changed_offsets(layout, &changes) {
                let at = AbsCellKey::from_local(owner, anchor);
                return self.write_pivot_cells(at, cache, layout, &offsets);
            }
        }

        let source = &pivot.calculation.built_from.plan.source;
        let laid_out = match pivot_layout(self.model_rows(), cache, source, LayoutFor::Cells) {
            Ok(laid_out) => laid_out,
            Err(error) => return self.show_pivot_error(owner, pivot, error, None),
        };
        // A dashboard has no columns, and core anchors a chart's copy of a worksheet pivot right of
        // the last column. Such a pivot keeps its layout and `pivotOutput` reads the cells from the
        // cache. No cell changes, so no sheet is dirty.
        if anchor.1 as usize >= self.sheets[owner].cells.n_cols() {
            footprints[index].attempt = None;
            pivot.attempt = None;
            pivot.calculation.error = None;
            pivot.layout = Some(Rc::new(laid_out.layout));
            return false;
        }
        let Some(range) = SpillRange::new(anchor, laid_out.layout.rows, laid_out.layout.columns)
        else {
            return self.show_pivot_error(owner, pivot, FormulaError::Num, None);
        };

        footprints[index].attempt = Some(range);
        // Excel refuses output over any table a model pivot reads.
        let meets_related = pivot
            .calculation
            .related
            .iter()
            .flat_map(|rects| rects.iter())
            .any(|rect| rect.sheet == owner && rect.meets(range));
        if meets_related || meets_upstream_source(footprints, index, range) {
            return self.show_pivot_error(owner, pivot, FormulaError::Spill, Some(range));
        }

        self.install_pivot_output(owner, pivot, laid_out, range)
    }
}
