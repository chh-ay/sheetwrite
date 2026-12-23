//! What pivots show, kept while an edit may be taken back.

use std::collections::BTreeMap;
use std::rc::Rc;

use super::source::SourceRect;
use super::{Pivot, PivotRegistry, SourceRef};
use crate::pivot::PivotLayout;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::types::{CellKey, FormulaError};

/// The sheet of a pivot and its place among the sheet's pivots.
type PivotKey = (SheetHandle, usize);

/// The pivots that an edit changed, as they were before it. One that isn't here is as
/// it was.
#[derive(Default)]
pub(super) struct PivotsBeforeEdit(BTreeMap<PivotKey, ShownPivot>);

/// Without the cache that it was made from.
struct ShownPivot {
    source: Option<SourceRect>,
    related: Option<Box<[SourceRect]>>,
    layout: Option<Rc<PivotLayout>>,
    error: Option<FormulaError>,
    attempt: Option<SpillRange>,
    was_waiting: bool,
}

/// Notes what a pivot shows now, unless nobody asked for it or an older state is
/// noted. Everything that changes a pivot in an edit calls this first.
pub(super) fn note_pivot(
    notes: Option<&mut PivotsBeforeEdit>,
    key: PivotKey,
    pivot: &Pivot,
    was_waiting: bool,
) {
    let Some(noted) = notes else {
        return;
    };
    noted.0.entry(key).or_insert_with(|| ShownPivot {
        source: pivot.source,
        related: pivot.related.clone(),
        layout: pivot.layout.clone(),
        error: pivot.error,
        attempt: pivot.attempt,
        was_waiting,
    });
}

/// Where a pivot starts and what it reads, which a move of cells changes.
pub(crate) struct PivotPlace {
    anchor: CellKey,
    source: SourceRef,
}

#[cfg(test)]
impl Pivot {
    fn described(&self) -> String {
        let Self {
            saved,
            cache: _,   // compared by its answers
            answers: _, // likewise
            source,
            related,
            layout,
            error,
            attempt,
            pending,
        } = self;
        let super::SheetPivot {
            id,
            source: saved_source,
            anchor,
            definition: _, // no edit changes it: it comes from the sheet's owner
        } = saved;

        let lines = layout
            .as_ref()
            .map(|shown| (shown.rows, shown.columns, shown.header_rows));
        format!(
            "{id} at {anchor:?} of {saved_source:?}: reads {source:?} {related:?}, shows {lines:?} {error:?} in {attempt:?}, waits {}",
            !pending.is_empty()
        )
    }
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

    /// All of each pivot but its answers, which [`CellStore`] has to be asked for.
    #[cfg(test)]
    pub(crate) fn described(&self) -> Vec<String> {
        let Self {
            sheets,
            footprints: _,    // filled anew by each pass
            anchor_counts: _, // likewise
            before_edit,
        } = self;

        let pivots = sheets
            .iter()
            .flat_map(|(sheet, pivots)| pivots.iter().map(move |pivot| (sheet, pivot)));
        let mut lines: Vec<_> = pivots
            .map(|(sheet, pivot)| format!("pivot on {sheet:?}: {}", pivot.described()))
            .collect();
        lines.push(format!("pivots are noted {}", before_edit.is_some()));
        lines
    }

    /// From now on, notes each pivot before its first change.
    pub(crate) fn note_changes(&mut self) {
        self.before_edit = Some(PivotsBeforeEdit::default());
    }

    pub(crate) fn forget_changes(&mut self) {
        self.before_edit = None;
    }

    /// The pivots show what they showed at [`Self::note_changes`]. The caches of those
    /// that changed may not fit, so each is made again at the next change of its source.
    pub(crate) fn restore_changes(&mut self) {
        let noted = self.before_edit.take().unwrap_or_default();
        for ((sheet, index), before) in noted.0 {
            let pivots = self.sheets.get_mut(&sheet);
            let Some(pivot) = pivots.and_then(|on_sheet| on_sheet.get_mut(index)) else {
                continue;
            };
            pivot.source = before.source;
            pivot.related = before.related;
            pivot.layout = before.layout;
            pivot.error = before.error;
            pivot.attempt = before.attempt;
            pivot.cache = None;
            pivot.answers = Some(Box::default());
            pivot.pending.clear();
            pivot.pending.rebuild = before.was_waiting;
        }
    }
}
