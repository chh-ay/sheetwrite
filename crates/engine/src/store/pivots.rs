//! Pivot output is never a formula entry, so pivots stay out of formula sources, snapshots,
//! `ISFORMULA` and transfer. Core keeps the definitions and sends them again after a transfer. Each
//! recompute pass records the source rows it changed ([`CellStore::capture_pivot_changes`]); after
//! it, [`CellStore::settle_pivots`] updates those rows in the caches, writes the changed output
//! cells and recomputes the formulas that read them.
//!
//! `pivot` calculates what a pivot shows and knows no sheet; here its source is read and its output
//! placed.

mod answers;
mod changed_rows;
mod moved;
mod output;
mod payload;
mod questions;
mod refresh;
mod settle;
pub(super) mod shown;
pub(super) mod source;
#[cfg(test)]
pub(crate) mod tests;

pub use questions::PivotFields;
pub use questions::PivotOutput;
pub(super) use questions::STATUS_STRIDE;

use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use self::answers::AnswersOnDemand;
use self::changed_rows::Pending;
use self::payload::decode_definitions;
use self::settle::Footprint;
use self::shown::PivotsBeforeEdit;
use self::source::SourceRect;
use crate::pivot::{PivotCache, PivotDefinition, PivotLayout};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::relationships::ColumnRef;
use crate::store::CellStore;
use crate::types::{CellKey, FormulaError};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum SourceRef {
    /// Inclusive rows and columns; the first row holds the headers.
    Range {
        sheet: SheetHandle,
        rows: (u32, u32),
        columns: (u32, u32),
    },
    Table(String),
    Model {
        table: String,
        fields: Vec<ColumnRef>,
    },
    Invalid,
}

#[derive(Clone, Debug, PartialEq)]
struct SheetPivot {
    id: String,
    source: SourceRef,
    anchor: CellKey,
    definition: PivotDefinition,
}

pub(super) struct Pivot {
    saved: SheetPivot,
    /// `None` until built, and after a source error, a failed build, a
    /// cycle, or while its anchor collides with another pivot's.
    cache: Option<PivotCache>,
    /// In place of the cache, after an edit that changed it was taken back.
    answers: Option<Box<AnswersOnDemand>>,
    source: Option<SourceRect>,
    /// Every table a model pivot reads, base table first. Edits in them rebuild it, and output over
    /// any of them shows `#SPILL!`.
    related: Option<Box<[SourceRect]>>,
    layout: Option<Rc<PivotLayout>>,
    error: Option<FormulaError>,
    attempt: Option<SpillRange>,
    pending: Pending,
}

// The registry's `Vec<Pivot>` keeps spare slots, so every byte here is retained several times over.
// Native test builds carry test-only fields.
#[cfg(target_arch = "wasm32")]
assert_size!(Pivot, 1104);

impl Pivot {
    fn refilters_to(&self, next: &SheetPivot) -> bool {
        self.saved.source == next.source
            && self.saved.anchor == next.anchor
            && self.cache.is_some()
            && self.saved.definition.same_but_row_filters(&next.definition)
    }

    fn new(saved: SheetPivot) -> Self {
        Self {
            saved,
            cache: None,
            answers: None,
            source: None,
            related: None,
            layout: None,
            error: None,
            attempt: None,
            pending: Pending {
                rebuild: true,
                ..Pending::default()
            },
        }
    }

    /// Leaves out the slot in `Vec<Pivot>`, which the registry counts.
    fn heap_bytes(&self) -> usize {
        let saved = &self.saved;
        let table = match &saved.source {
            SourceRef::Table(id) => id.capacity(),
            SourceRef::Model { table, fields } => {
                table.capacity()
                    + fields.capacity() * size_of::<ColumnRef>()
                    + fields
                        .iter()
                        .map(|field| field.table.capacity() + field.column.capacity())
                        .sum::<usize>()
            }
            SourceRef::Range { .. } | SourceRef::Invalid => 0,
        };

        saved.id.capacity()
            + table
            + saved.definition.retained_bytes()
            + self.cache.as_ref().map_or(0, PivotCache::retained_bytes)
            + self
                .layout
                .as_deref()
                .map_or(0, PivotLayout::retained_bytes)
            + self.pending.rows.capacity() * size_of::<u32>()
            + self
                .related
                .as_ref()
                .map_or(0, |rects| rects.len() * size_of::<SourceRect>())
    }
}

#[derive(Default)]
pub(crate) struct PivotRegistry {
    sheets: BTreeMap<SheetHandle, Vec<Pivot>>,
    /// Scratch buffers, so a recompute does not allocate: every pivot's footprint in registry
    /// order, and the anchor counts of one sheet.
    footprints: Vec<Footprint>,
    anchor_counts: FxHashMap<CellKey, usize>,
    /// While an edit may be taken back.
    before_edit: Option<PivotsBeforeEdit>,
}

impl PivotRegistry {
    pub(crate) fn retained_bytes(&self) -> usize {
        // A B-tree entry costs its key and value plus a share of the node.
        const BTREE_ENTRY_OVERHEAD: usize = 8;
        let scratch = self.footprints.capacity() * size_of::<Footprint>()
            + self.anchor_counts.capacity() * size_of::<(CellKey, usize)>();
        size_of::<Self>()
            + scratch
            + self
                .sheets
                .values()
                .map(|pivots| {
                    size_of::<usize>()
                        + size_of::<Vec<Pivot>>()
                        + BTREE_ENTRY_OVERHEAD
                        + pivots.capacity() * size_of::<Pivot>()
                        + pivots.iter().map(Pivot::heap_bytes).sum::<usize>()
                })
                .sum::<usize>()
    }

    fn pivots_mut(&mut self) -> impl Iterator<Item = &mut Pivot> {
        self.sheets.values_mut().flatten()
    }

    fn is_idle(&self) -> bool {
        self.sheets
            .values()
            .flatten()
            .all(|pivot| pivot.pending.is_empty())
    }

    fn refresh_footprints(&mut self) {
        self.footprints.clear();
        self.footprints
            .extend(self.sheets.iter().flat_map(|(&owner, pivots)| {
                pivots.iter().map(move |pivot| Footprint {
                    owner,
                    source: pivot.source,
                    attempt: pivot.attempt,
                })
            }));
    }
}

impl CellStore {
    pub fn set_pivots(&mut self, sheet: u32, numbers: &[f64], strings: Vec<String>) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if !self.is_live(handle) {
            return false;
        }
        let Some(definitions) = decode_definitions(numbers, &strings) else {
            return false;
        };
        if definitions.is_empty() && self.pivots.is_none() {
            return true;
        }

        let mut registry = self.pivots.take().unwrap_or_default();
        let mut previous: Vec<Option<Pivot>> = registry
            .sheets
            .remove(&handle)
            .unwrap_or_default()
            .into_iter()
            .map(Some)
            .collect();
        let mut next = Vec::with_capacity(definitions.len());
        for definition in definitions {
            let kept = previous
                .iter_mut()
                .find(|slot| {
                    slot.as_ref()
                        .is_some_and(|pivot| pivot.saved.id == definition.id)
                })
                .and_then(Option::take);
            match kept {
                Some(pivot) if pivot.saved == definition => next.push(pivot),
                // This is a slicer click: the cache moves only the rows the new filters add or
                // drop.
                Some(mut pivot) if pivot.refilters_to(&definition) => {
                    pivot.saved = definition;
                    pivot.pending.refilter = true;
                    self.sheets[handle]
                        .formulas
                        .mark_cell_dirty(pivot.saved.anchor);
                    next.push(pivot);
                }
                replaced => {
                    self.remove_moved_pivot_output(handle, replaced, definition.anchor);
                    let data = &mut self.sheets[handle];
                    data.formulas.mark_cell_dirty(definition.anchor);
                    next.push(Pivot::new(definition));
                }
            }
        }
        for removed in previous.into_iter().flatten() {
            self.remove_pivot_output(handle, removed.saved.anchor);
        }

        if !next.is_empty() {
            registry.sheets.insert(handle, next);
        }
        self.pivots = (!registry.sheets.is_empty()).then_some(registry);
        true
    }

    /// Removes it only when its new definition moves it to `anchor`; otherwise the old cells stay
    /// behind.
    fn remove_moved_pivot_output(
        &mut self,
        sheet: SheetHandle,
        replaced: Option<Pivot>,
        anchor: CellKey,
    ) {
        if let Some(old) = replaced.filter(|old| old.saved.anchor != anchor) {
            self.remove_pivot_output(sheet, old.saved.anchor);
        }
    }

    /// Pivots that read the sheet show `#REF!`.
    /// Returns those that the sheet had.
    pub(super) fn forget_pivot_sheet(&mut self, sheet: SheetHandle) -> Vec<Pivot> {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return Vec::new();
        };
        let forgotten = registry.sheets.remove(&sheet).unwrap_or_default();
        for pivot in registry.pivots_mut() {
            pivot.pending.rebuild = true;
        }
        if registry.sheets.is_empty() && registry.before_edit.is_none() {
            self.pivots = None;
        }

        forgotten
    }

    /// For a sheet whose edit is taken back.
    pub(super) fn put_pivots_back(&mut self, sheet: SheetHandle, pivots: Vec<Pivot>) {
        if !pivots.is_empty() {
            let registry = self.pivots.get_or_insert_default();
            registry.sheets.insert(sheet, pivots);
        }
    }

    /// Returns whether any pivot reads a model source.
    pub(crate) fn invalidate_model_pivots(&mut self) -> bool {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return false;
        };
        let mut found = false;
        for pivot in registry.pivots_mut() {
            if matches!(pivot.saved.source, SourceRef::Model { .. }) {
                pivot.pending.rebuild = true;
                found = true;
            }
        }
        found
    }

    pub(crate) fn invalidate_table_pivots(&mut self) {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return;
        };
        for pivot in registry.pivots_mut() {
            if matches!(
                pivot.saved.source,
                SourceRef::Table(_) | SourceRef::Model { .. }
            ) {
                pivot.pending.rebuild = true;
            }
        }
    }
}
