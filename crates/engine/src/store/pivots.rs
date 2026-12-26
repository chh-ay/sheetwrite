//! Pivot output is never a formula entry, so pivots stay out of formula sources, snapshots,
//! `ISFORMULA` and transfer. Core keeps the definitions and sends them again after a transfer. Each
//! recompute pass records the source rows it changed ([`CellStore::capture_pivot_changes`]); after
//! it, [`CellStore::settle_pivots`] updates those rows in the caches, writes the changed output
//! cells and recomputes the formulas that read them.
//!
//! `pivot` calculates what a pivot shows and knows no sheet; here its source is read and its output
//! placed.

mod answers;
mod built_from;
mod changed_rows;
mod columns_and_items;
mod dashboard;
mod from_document;
mod in_view;
mod memory;
mod moved;
mod output;
mod payload;
mod pivot_cell;
mod questions;
mod refresh;
mod settle;
pub(super) mod shown;
pub(super) mod source;
#[cfg(test)]
pub(crate) mod tests;

pub use columns_and_items::PivotSourceColumn;
pub use dashboard::{DashboardChoice, PivotCells, ShownDashboardItem};
pub use in_view::{PivotButton, PivotFormats, PivotInView, PivotRowDepth, VisibleCells};
pub use memory::{PivotMemory, SlicerItem};
pub use pivot_cell::{PivotCell, PivotCellItem, PivotCellPart};
pub use questions::PivotFields;
pub use questions::PivotOutput;
pub(super) use questions::STATUS_STRIDE;

use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_document::ModelColumn;

use self::answers::AnswersOnDemand;
use self::built_from::{BuiltFrom, PivotPlan};
use self::changed_rows::{Pending, RecentRows};
use self::payload::{decode_definitions, SentPivot};
use self::settle::Footprint;
use self::shown::PivotsBeforeEdit;
use self::source::SourceRect;
use crate::families::AwaitedModules;
use crate::pivot::{PivotCache, PivotLayout};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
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
        fields: Vec<ModelColumn>,
    },
    Invalid,
}

#[derive(Clone, Debug, PartialEq)]
struct SheetPivot {
    id: String,
    anchor: CellKey,
    /// `setPivots` sent the others, until all pivots are in the document.
    is_of_document: bool,
}

/// A pivot in cells: what it shows is calculated, then placed.
pub(super) struct Pivot {
    saved: SheetPivot,
    calculation: PivotCalculation,
    layout: Option<Rc<PivotLayout>>,
    /// In place of the cache, after an edit that changed it was taken back.
    answers: Option<Box<AnswersOnDemand>>,
    attempt: Option<SpillRange>,
    /// Why the output isn't in the cells, though it is calculated.
    placing_error: Option<FormulaError>,
    /// The output has to be placed again, though it may be the same.
    readmit: bool,
    recent: RecentRows,
}

/// What a pivot shows, wherever that is seen. It knows no cell of its own.
struct PivotCalculation {
    plan: Rc<PivotPlan>,
    built_from: Rc<BuiltFrom>,
    /// The modules that its measures miss.
    awaited: AwaitedModules,
    /// `None` until built, and after a source error, a failed build, a
    /// cycle, or while its anchor collides with another pivot's.
    cache: Option<PivotCache>,
    source: Option<SourceRect>,
    /// Every table a model pivot reads, base table first. Edits in them rebuild it, and output over
    /// any of them shows `#SPILL!`.
    related: Option<Box<[SourceRect]>>,
    /// Why it can't be calculated.
    error: Option<FormulaError>,
    pending: Pending,
}

// The registry's `Vec<Pivot>` keeps spare slots, so every byte here is retained several times over.
// Native test builds carry test-only fields.
#[cfg(target_arch = "wasm32")]
assert_size!(Pivot, 856);

impl Pivot {
    fn new(saved: SheetPivot, plan: Rc<PivotPlan>) -> Self {
        Self {
            saved,
            calculation: PivotCalculation::new(plan),
            layout: None,
            answers: None,
            attempt: None,
            placing_error: None,
            readmit: false,
            recent: RecentRows::from_now(),
        }
    }

    /// What its first cell shows in place of the output.
    fn error(&self) -> Option<FormulaError> {
        self.calculation.error.or(self.placing_error)
    }

    fn wait_for_nothing(&mut self) {
        self.readmit = false;
        self.calculation.pending.clear();
    }

    const fn is_waiting(&self) -> bool {
        self.readmit || !self.calculation.pending.is_empty()
    }
}

impl PivotCalculation {
    fn new(plan: Rc<PivotPlan>) -> Self {
        let built_from = Rc::new(BuiltFrom::nothing(Rc::clone(&plan)));
        Self {
            plan,
            built_from,
            awaited: AwaitedModules::default(),
            cache: None,
            source: None,
            related: None,
            error: None,
            pending: Pending {
                rebuild: true,
                ..Pending::default()
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct PivotRegistry {
    sheets: BTreeMap<SheetHandle, Vec<Pivot>>,
    /// Scratch buffers, so a recompute does not allocate: every pivot's footprint in registry
    /// order, and the anchor counts of one sheet.
    footprints: Vec<Footprint>,
    anchor_counts: FxHashMap<CellKey, usize>,
    /// Of the document's pivots and tables, when the pivots got their plans.
    planned_revision: Option<u64>,
    /// While an edit may be taken back.
    before_edit: Option<PivotsBeforeEdit>,
}

impl PivotRegistry {
    fn pivots_mut(&mut self) -> impl Iterator<Item = &mut Pivot> {
        self.sheets.values_mut().flatten()
    }

    fn is_idle(&self) -> bool {
        self.sheets
            .values()
            .flatten()
            .all(|pivot| !pivot.is_waiting())
    }

    fn refresh_footprints(&mut self) {
        self.footprints.clear();
        self.footprints
            .extend(self.sheets.iter().flat_map(|(&owner, pivots)| {
                pivots.iter().map(move |pivot| Footprint {
                    owner,
                    source: pivot.calculation.source,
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
        if definitions
            .iter()
            .any(|sent| self.pivot_of_document(&sent.saved.id).is_some())
        {
            return false;
        }
        if definitions.is_empty() && self.pivots.is_none() {
            return true;
        }

        let mut registry = self.pivots.take().unwrap_or_default();
        let on_sheet = registry.sheets.remove(&handle).unwrap_or_default();
        let (of_document, sent): (Vec<_>, Vec<_>) = on_sheet
            .into_iter()
            .partition(|pivot| pivot.saved.is_of_document);
        let mut previous: Vec<Option<Pivot>> = sent.into_iter().map(Some).collect();
        let mut next = Vec::with_capacity(definitions.len());
        for SentPivot { saved, plan } in definitions {
            let kept = previous
                .iter_mut()
                .find(|slot| {
                    slot.as_ref()
                        .is_some_and(|pivot| pivot.saved.id == saved.id)
                })
                .and_then(Option::take);
            match kept {
                Some(pivot) if pivot.saved == saved && pivot.calculation.plan == plan => {
                    next.push(pivot);
                }
                Some(mut pivot) if pivot.saved.anchor == saved.anchor => {
                    pivot.saved = saved;
                    pivot.calculation.plan = plan;
                    self.sheets[handle]
                        .formulas
                        .mark_cell_dirty(pivot.saved.anchor);
                    next.push(pivot);
                }
                replaced => {
                    self.remove_moved_pivot_output(handle, replaced, saved.anchor);
                    let data = &mut self.sheets[handle];
                    data.formulas.mark_cell_dirty(saved.anchor);
                    next.push(Pivot::new(saved, plan));
                }
            }
        }
        for removed in previous.into_iter().flatten() {
            self.remove_pivot_output(handle, removed.saved.anchor);
        }

        // The questions name a sent pivot by its place, so those come first.
        next.extend(of_document);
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

    /// Returns those that the sheet had.
    pub(super) fn remove_pivots_on(&mut self, sheet: SheetHandle) -> Vec<Pivot> {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return Vec::new();
        };
        let removed = registry.sheets.remove(&sheet).unwrap_or_default();
        if registry.sheets.is_empty() && registry.before_edit.is_none() {
            self.pivots = None;
        }

        removed
    }

    /// For a sheet whose edit is taken back.
    pub(super) fn put_pivots_back(&mut self, sheet: SheetHandle, pivots: Vec<Pivot>) {
        if !pivots.is_empty() {
            let registry = self.pivots.get_or_insert_default();
            registry.sheets.insert(sheet, pivots);
        }
    }
}
