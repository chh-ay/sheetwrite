//! What pivots show, kept while an edit may be taken back.

use super::source::SourceRect;
use super::PivotRegistry;
use crate::pivot::PivotLayout;
use crate::spill::SpillRange;
use crate::types::FormulaError;

/// Without the cache that it was made from.
pub(crate) struct ShownPivot {
    source: Option<SourceRect>,
    related: Option<Box<[SourceRect]>>,
    layout: Option<PivotLayout>,
    error: Option<FormulaError>,
    attempt: Option<SpillRange>,
}

impl PivotRegistry {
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
