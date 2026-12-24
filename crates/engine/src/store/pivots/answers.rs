//! What a pivot answers beside the cells it shows: the rows behind a value, the +/-
//! buttons, and the whole output of one on a dashboard.

use std::cell::OnceCell;

use super::{Pivot, PivotDefinition, StoreSource};
use crate::pivot::{PivotCache, PivotLayout};
use crate::store::CellStore;
use crate::types::FormulaError;

/// An edit that is taken back throws the answers of a pivot away that it changed. Saving
/// them would cost every edit a copy, and most aren't taken back. The first question
/// builds them again.
#[derive(Default)]
pub(super) struct AnswersOnDemand(OnceCell<Option<BuiltAnswers>>);

/// The layout points into the cache, so both are built together.
struct BuiltAnswers {
    cache: PivotCache,
    layout: PivotLayout,
}

impl CellStore {
    /// `None` for a pivot that shows an error or nothing yet.
    pub(super) fn answers_of<'s>(
        &'s self,
        pivot: &'s Pivot,
    ) -> Option<(&'s PivotCache, &'s PivotLayout)> {
        let shown = pivot.layout.as_deref()?;
        if let Some(cache) = &pivot.cache {
            return Some((cache, shown));
        }

        let built = pivot
            .answers
            .as_deref()?
            .0
            .get_or_init(|| self.built_answers(pivot));
        built.as_ref().map(|both| (&both.cache, &both.layout))
    }

    fn built_answers(&self, pivot: &Pivot) -> Option<BuiltAnswers> {
        let saved = &pivot.saved;
        let mut source = self.read_pivot_source(&saved.source).ok()?;
        if let Some(model) = source.model.as_mut() {
            model.list_items(&saved.definition);
        }

        let cache = self.built_cache(&saved.definition, &source).ok()?;
        let laid_out = self.pivot_layout(&cache, &saved.source).ok()?;
        Some(BuiltAnswers {
            cache,
            layout: laid_out.layout,
        })
    }

    pub(super) fn built_cache(
        &self,
        definition: &PivotDefinition,
        source: &StoreSource<'_>,
    ) -> Result<PivotCache, FormulaError> {
        let mut built = PivotCache::build(definition, source)?;
        built.name_measures(|id| {
            let measure = self.measure_by_id(id);
            measure.map(|found| found.to.column.clone())
        });
        Ok(built)
    }
}

#[cfg(test)]
impl CellStore {
    /// What the grid asks of each pivot beside its cells.
    pub(crate) fn pivot_answers_described(&self) -> Vec<String> {
        let pivots = self.pivots.as_deref().into_iter().flat_map(|registry| {
            let sheets = registry.sheets.iter();
            sheets.flat_map(|(&sheet, own)| (0..own.len()).map(move |index| (sheet, index)))
        });

        let answers = pivots.flat_map(|(sheet, index)| {
            let output = self.pivot_output_family(sheet, index);
            let (rows, columns) = (output.layout[0] as usize, output.layout[1] as usize);
            let places = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
            let behind: Vec<_> = places
                .map(|(row, column)| self.pivot_detail_rows(sheet, index, row, column))
                .collect();
            [
                format!("pivot {index} on {sheet:?} has rows {behind:?}"),
                format!("its output {output:?}"),
                format!(
                    "its depths {:?}",
                    self.pivot_row_depths_family(sheet, index, 0, rows)
                ),
                format!(
                    "its buttons {:?}",
                    self.pivot_expand_buttons(sheet, index, 0, rows)
                ),
            ]
        });
        answers.collect()
    }
}
