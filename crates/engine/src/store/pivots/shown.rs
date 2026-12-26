use std::collections::BTreeMap;
use std::rc::Rc;

use super::built_from::{BuiltFrom, PivotPlan};
use super::source::SourceRect;
use super::{Pivot, PivotRegistry};
use crate::pivot::PivotLayout;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::types::{CellKey, FormulaError};

/// By its id, because pivots can come and go in the same edit.
type PivotKey = (SheetHandle, String);

#[derive(Default)]
pub(super) struct PivotsBeforeEdit(BTreeMap<PivotKey, ShownPivot>);

/// Without the cache that it was made from.
struct ShownPivot {
    plan: Rc<PivotPlan>,
    built_from: Rc<BuiltFrom>,
    source: Option<SourceRect>,
    related: Option<Box<[SourceRect]>>,
    layout: Option<Rc<PivotLayout>>,
    error: Option<FormulaError>,
    placing_error: Option<FormulaError>,
    attempt: Option<SpillRange>,
    was_waiting: bool,
}

/// Does nothing when nobody asked for it or an older state is noted. Everything that changes a
/// pivot in an edit calls this first.
pub(super) fn note_pivot(
    notes: Option<&mut PivotsBeforeEdit>,
    sheet: SheetHandle,
    pivot: &Pivot,
    was_waiting: bool,
) {
    let Some(noted) = notes else {
        return;
    };
    let key = (sheet, pivot.saved.id.clone());
    noted.0.entry(key).or_insert_with(|| ShownPivot {
        plan: Rc::clone(&pivot.calculation.plan),
        built_from: Rc::clone(&pivot.calculation.built_from),
        source: pivot.calculation.source,
        related: pivot.calculation.related.clone(),
        layout: pivot.layout.clone(),
        error: pivot.calculation.error,
        placing_error: pivot.placing_error,
        attempt: pivot.attempt,
        was_waiting,
    });
}

pub(crate) struct PivotPlace {
    anchor: CellKey,
    plan: Rc<PivotPlan>,
}

#[cfg(test)]
impl Pivot {
    fn described(&self) -> String {
        let Self {
            saved,
            calculation,
            layout,
            answers: _, // compared by themselves
            attempt,
            placing_error,
            readmit: _, // counted in what waits
            recent: _,  // says only what a reader need not read again
        } = self;
        let super::PivotCalculation {
            plan,
            built_from: _, // compared by its answers, which read it
            awaited: _,    // it only says when to build again
            cache: _,      // compared by its answers
            source,
            related,
            error,
            pending,
        } = calculation;

        let super::SheetPivot {
            id,
            anchor,
            is_of_document,
        } = saved;
        let lines = layout
            .as_ref()
            .map(|shown| (shown.rows, shown.columns, shown.header_rows));
        format!(
            "{id} at {anchor:?} of {plan:?} (document {is_of_document}): reads {source:?} {related:?}, shows {lines:?} {error:?} {placing_error:?} in {attempt:?}, waits {}",
            !pending.is_empty() || self.readmit
        )
    }
}

impl PivotRegistry {
    /// Of those that `setPivots` sent, in the order of the registry. The document puts its own
    /// back.
    pub(crate) fn places(&self) -> Vec<PivotPlace> {
        let pivots = self.sheets.values().flatten();
        pivots
            .filter(|pivot| !pivot.saved.is_of_document)
            .map(|pivot| PivotPlace {
                anchor: pivot.saved.anchor,
                plan: Rc::clone(&pivot.calculation.plan),
            })
            .collect()
    }

    pub(crate) fn restore_places(&mut self, places: Vec<PivotPlace>) {
        let sent = self
            .pivots_mut()
            .filter(|pivot| !pivot.saved.is_of_document);
        for (pivot, before) in sent.zip(places) {
            let is_same = pivot.saved.anchor == before.anchor
                && Rc::ptr_eq(&pivot.calculation.plan, &before.plan);
            if !is_same {
                pivot.saved.anchor = before.anchor;
                pivot.calculation.plan = before.plan;
                pivot.calculation.pending.rebuild = true;
                pivot.readmit = true;
            }
        }
    }

    pub(crate) fn output_ranges(
        &self,
        sheet: SheetHandle,
    ) -> impl Iterator<Item = SpillRange> + '_ {
        let pivots = self.sheets.get(&sheet).into_iter().flatten();
        pivots.filter_map(|pivot| pivot.attempt)
    }

    /// Leaves out its answers, which [`CellStore`] has to be asked for.
    #[cfg(test)]
    pub(crate) fn described(&self) -> Vec<String> {
        let Self {
            sheets,
            footprints: _,       // filled anew by each pass
            anchor_counts: _,    // likewise
            planned_revision: _, // it only says when to plan again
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

    pub(crate) fn note_changes(&mut self) {
        self.before_edit = Some(PivotsBeforeEdit::default());
    }

    pub(crate) fn forget_changes(&mut self) {
        self.before_edit = None;
    }

    /// The pivots show what they did at [`Self::note_changes`]. The caches of those that changed
    /// may not fit, so each is made again at the next change of its source.
    pub(crate) fn restore_changes(&mut self) {
        let noted = self.before_edit.take().unwrap_or_default();
        for ((sheet, id), before) in noted.0 {
            let mut pivots = self.sheets.get_mut(&sheet).into_iter().flatten();
            let Some(pivot) = pivots.find(|pivot| pivot.saved.id == id) else {
                continue;
            };
            pivot.calculation.plan = before.plan;
            pivot.calculation.built_from = before.built_from;
            pivot.calculation.source = before.source;
            pivot.calculation.related = before.related;
            pivot.layout = before.layout;
            pivot.calculation.error = before.error;
            pivot.placing_error = before.placing_error;
            pivot.attempt = before.attempt;
            pivot.calculation.cache = None;
            pivot.answers = Some(Box::default());
            pivot.wait_for_nothing();
            pivot.recent.forget();
            pivot.calculation.pending.rebuild = before.was_waiting;
        }
    }
}
