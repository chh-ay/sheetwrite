//! What pivots show, kept while an edit may be taken back.

use super::source::SourceRect;
use super::{PivotRegistry, SourceRef};
use crate::pivot::PivotLayout;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::types::{CellKey, FormulaError};

/// Without the cache that it was made from.
pub(crate) struct ShownPivot {
    source: Option<SourceRect>,
    related: Option<Box<[SourceRect]>>,
    layout: Option<PivotLayout>,
    error: Option<FormulaError>,
    attempt: Option<SpillRange>,
}

/// Where a pivot starts and what it reads, which a move of cells changes.
pub(crate) struct PivotPlace {
    anchor: CellKey,
    source: SourceRef,
}

impl PivotRegistry {
    /// In the order of the registry.
    pub(crate) fn places(&self) -> Vec<PivotPlace> {
        let pivots = self.sheets.values().flatten();
        pivots
            .map(|pivot| PivotPlace {
                anchor: pivot.saved.anchor,
                source: pivot.saved.source.clone(),
            })
            .collect()
    }

    pub(crate) fn restore_places(&mut self, places: Vec<PivotPlace>) {
        for (pivot, before) in self.pivots_mut().zip(places) {
            let saved = &mut pivot.saved;
            if saved.anchor != before.anchor || saved.source != before.source {
                saved.anchor = before.anchor;
                saved.source = before.source;
                pivot.pending.rebuild = true;
                pivot.pending.readmit = true;
            }
        }
    }

    /// The cells that the pivots of a sheet fill.
    pub(crate) fn output_ranges(
        &self,
        sheet: SheetHandle,
    ) -> impl Iterator<Item = SpillRange> + '_ {
        let pivots = self.sheets.get(&sheet).into_iter().flatten();
        pivots.filter_map(|pivot| pivot.attempt)
    }

    /// What a pivot is and shows, but not whether it has a cache, for tests.
    #[cfg(test)]
    pub(crate) fn described(&self) -> impl Iterator<Item = String> + '_ {
        let pivots = self
            .sheets
            .iter()
            .flat_map(|(sheet, pivots)| pivots.iter().map(move |pivot| (sheet, pivot)));
        pivots.map(|(sheet, pivot)| {
            let lines = pivot.layout.as_ref().map(|layout| (layout.rows, layout.columns));
            format!(
                "pivot of {sheet:?} at {:?} from {:?}: reads {:?} {:?}, shows {lines:?} {:?} in {:?}, waits {}",
                pivot.saved.anchor,
                pivot.saved.source,
                pivot.source,
                pivot.related,
                pivot.error,
                pivot.attempt,
                !pivot.pending.is_empty()
            )
        })
    }

    /// In the order of the registry.
    pub(crate) fn shown(&self) -> Vec<ShownPivot> {
        let pivots = self.sheets.values().flatten();
        pivots
            .map(|pivot| ShownPivot {
                source: pivot.source,
                related: pivot.related.clone(),
                layout: pivot.layout.clone(),
                error: pivot.error,
                attempt: pivot.attempt,
            })
            .collect()
    }

    /// The sources and outputs are as they were at [`Self::shown`]. The caches may
    /// not be, so each is made again at the next change of its source.
    pub(crate) fn restore(&mut self, shown: Vec<ShownPivot>) {
        for (pivot, before) in self.pivots_mut().zip(shown) {
            pivot.source = before.source;
            pivot.related = before.related;
            pivot.layout = before.layout;
            pivot.error = before.error;
            pivot.attempt = before.attempt;
            pivot.cache = None;
            pivot.pending.clear();
        }
    }
}
