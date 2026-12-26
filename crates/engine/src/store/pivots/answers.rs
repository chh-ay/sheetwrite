//! A pivot answers more than its cells: the rows behind a value, the +/- buttons, and the whole
//! output of one on a dashboard.

use std::cell::OnceCell;

use rustc_hash::FxHashMap;

use super::source::OpenSource;
use super::{Pivot, PivotCalculation, SourceRef};
use crate::pivot::{LayoutFor, PivotCache, PivotChartData, PivotDefinition, PivotLayout};
use crate::store::model_layout::pivot_layout;
use crate::store::model_rows::ModelRows;
use crate::store::CellStore;
use crate::types::{FormulaError, Value};

/// An edit that is taken back throws the answers of the pivots it changed away. Saving them would
/// cost every edit a copy, and most aren't taken back.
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
        if let Some(cache) = &pivot.calculation.cache {
            return Some((cache, shown));
        }
        self.answers_on_demand(pivot)
            .map(|both| (&both.cache, &both.layout))
    }

    /// Also of a pivot whose output has no place. `None` when it can't be calculated or isn't yet.
    fn cache_of<'s>(&'s self, pivot: &'s Pivot) -> Option<&'s PivotCache> {
        if pivot.calculation.error.is_some() {
            return None;
        }
        let kept = pivot.calculation.cache.as_ref();
        kept.or_else(|| self.answers_on_demand(pivot).map(|both| &both.cache))
    }

    fn answers_on_demand<'s>(&'s self, pivot: &'s Pivot) -> Option<&'s BuiltAnswers> {
        let answers = &pivot.answers.as_deref()?.0;
        let built = answers.get_or_init(|| self.built_answers(&pivot.calculation));
        built.as_ref()
    }

    fn built_answers(&self, calculation: &PivotCalculation) -> Option<BuiltAnswers> {
        let plan = &calculation.built_from.plan;
        let rows = self.model_rows();
        let mut source = OpenSource::open(&calculation.built_from, rows).ok()?;
        if let Some(model) = source.model.as_mut() {
            model.list_items(&plan.definition);
        }

        let cache = built_cache(&plan.definition, &source, rows).ok()?;
        let laid_out = pivot_layout(rows, &cache, &plan.source, LayoutFor::Cells).ok()?;
        Some(BuiltAnswers {
            cache,
            layout: laid_out.layout,
        })
    }
}

impl CellStore {
    /// Of the document.
    pub(super) fn pivot_in_cells(&self, id: &str) -> Option<&Pivot> {
        let mut pivots = self.pivots.as_deref()?.sheets.values().flatten();
        pivots.find(|pivot| pivot.saved.is_of_document && pivot.saved.id == id)
    }

    /// What a chart draws of the pivot `id` of the document, without a calculation of its own.
    /// `None` when there is no such pivot, or when it can't be calculated or isn't yet. `plotted`
    /// tells which of its values the chart draws, by their place.
    #[must_use]
    pub fn pivot_chart_data(
        &self,
        id: &str,
        plotted: impl Fn(usize) -> bool,
    ) -> Option<PivotChartData> {
        let pivot = self.pivot_in_cells(id)?;
        let cache = self.cache_of(pivot)?;
        self.chart_data_of(cache, &pivot.calculation.built_from.plan.source, plotted)
    }

    pub(super) fn chart_data_of(
        &self,
        cache: &PivotCache,
        source: &SourceRef,
        plotted: impl Fn(usize) -> bool,
    ) -> Option<PivotChartData> {
        let laid_out = pivot_layout(self.model_rows(), cache, source, LayoutFor::Chart).ok()?;
        let measures: FxHashMap<usize, f64> = laid_out
            .measures
            .iter()
            .filter_map(|cell| match cell.value {
                Value::Number(number) => Some((cell.offset, number)),
                Value::Blank | Value::Text(_) | Value::Bool(_) | Value::Error(_) => None,
            })
            .collect();
        let measure = |offset: usize| measures.get(&offset).copied();
        Some(cache.chart_data(&laid_out.layout, plotted, measure))
    }
}

pub(super) fn built_cache(
    definition: &PivotDefinition,
    source: &OpenSource<'_>,
    rows: ModelRows<'_>,
) -> Result<PivotCache, FormulaError> {
    let mut built = PivotCache::build(definition, source)?;
    built.name_measures(|id| {
        let measure = rows.measure(id);
        measure.map(|found| found.name.as_str().to_owned())
    });
    Ok(built)
}

#[cfg(test)]
impl CellStore {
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
