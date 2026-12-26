//! What a slicer or a timeline shows. It isn't in any cell, so it's calculated when a reader asks,
//! and the reader keeps the calculation for its next question. The workbook knows nothing of it.

use std::cell::OnceCell;
use std::rc::Rc;

use sheetwrite_document::{
    ItemsWithoutData, ListOrder, ObjectKey, OnDemandObject, Pivot as DocumentPivot,
    PivotAggregation, PivotAxes, PivotAxis, PivotFieldFilter, PivotFieldId, PivotFieldSummary,
    PivotFilters, PivotValue, PivotValueId, PivotValueSource, PivotValues, SlicerConnections,
};

use super::built_from::{OutOfDate, PivotPlan};
use super::refresh::refresh_cache;
use super::PivotCalculation;
use crate::cells::values_revision;
use crate::families::AwaitedModules;
use crate::pivot::PivotChartItem;
use crate::store::CellStore;
use crate::types::Value;

/// Belongs to one reader, such as a grid.
#[derive(Default)]
pub struct PivotMemory {
    kept: Vec<Kept>,
}

impl std::fmt::Debug for PivotMemory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let asked: Vec<_> = self.kept.iter().map(|kept| &kept.asked).collect();
        formatter
            .debug_struct("PivotMemory")
            .field("asked", &asked)
            .finish_non_exhaustive()
    }
}

struct Kept {
    asked: Asked,
    calculation: PivotCalculation,
    /// Of the cells when it was calculated.
    values_revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum What {
    Items,
    /// Only those with rows under the pivot's other filters.
    ItemsWithRows,
    FirstAndLastDay,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Asked {
    by: ObjectKey,
    what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlicerItem {
    pub item: Value,
    /// As the pivot shows it.
    pub label: Value,
    pub is_kept: bool,
    /// Under the pivot's other filters. Always, if the slicer shows items without rows like all
    /// others.
    pub has_rows: bool,
}

impl CellStore {
    /// `None` when there is no such slicer, or its pivot shows nothing.
    pub fn slicer_items(
        &self,
        slicer: &ObjectKey,
        memory: &mut PivotMemory,
    ) -> Option<Vec<SlicerItem>> {
        let OnDemandObject::Slicer(settings) = self.on_demand_object(slicer)? else {
            return None;
        };
        let (pivot, field) = self.filtered_by(&settings.connections)?;
        let lists_field = |filters: PivotFilters| {
            Some(DocumentPivot {
                axes: PivotAxes {
                    report_filters: PivotAxis::new(Vec::new())?,
                    rows: PivotAxis::new(vec![field.clone()])?,
                    columns: PivotAxis::new(Vec::new())?,
                },
                values: PivotValues::new(Vec::new())?,
                filters,
                ..pivot.clone()
            })
        };
        let plan_of = |filters: PivotFilters| {
            let mut plan = self.plan_of(&lists_field(filters)?).ok()?;
            plan.definition.sort_items(settings.is_descending);
            Some(plan)
        };
        let listed = |memory: &mut PivotMemory, what: What, filters: PivotFilters| {
            let by = slicer.clone();
            let kept = self.calculated(memory, Asked { by, what }, pivot, plan_of(filters)?);
            kept.cache.as_ref()?.row_items().ok()
        };

        let items = listed(memory, What::Items, PivotFilters::new(Vec::new())?)?;
        let with_rows = match settings.items_without_data {
            Some(ItemsWithoutData::Shown) => None,
            Some(ItemsWithoutData::Hidden) | None => {
                let filters = pivot.filters.as_slice().iter();
                let others = filters.filter(|filter| filter.field_id != *field);
                let kept = PivotFilters::new(others.cloned().collect())?;
                Some(listed(memory, What::ItemsWithRows, kept)?)
            }
        };

        let own_filter = pivot.filters.get(field);
        let own_plan = own_filter.and_then(|filter| plan_of(only(filter)?));
        Some(slicer_items_of(items, with_rows, own_plan.as_ref()))
    }

    /// Of the dates in the timeline's field. `None` when there is no such timeline, or no date.
    pub fn timeline_days(
        &self,
        timeline: &ObjectKey,
        memory: &mut PivotMemory,
    ) -> Option<(f64, f64)> {
        let OnDemandObject::Timeline(settings) = self.on_demand_object(timeline)? else {
            return None;
        };
        let (pivot, field) = self.filtered_by(&settings.connections)?;
        let day = |id: &str, aggregation: PivotAggregation| {
            Some(PivotValue {
                id: PivotValueId::new(id)?,
                order: ListOrder::new(0)?,
                source: PivotValueSource::Field(PivotFieldSummary {
                    field_id: field.clone(),
                    aggregation,
                    shown_as: None,
                }),
                caption: None,
                number_format: None,
            })
        };
        let first = day("first", PivotAggregation::Min)?;
        let last = day("last", PivotAggregation::Max)?;
        let nowhere = || PivotAxis::new(Vec::new());
        let summed_up = DocumentPivot {
            axes: PivotAxes {
                report_filters: nowhere()?,
                rows: nowhere()?,
                columns: nowhere()?,
            },
            values: PivotValues::new(vec![first, last])?,
            filters: PivotFilters::new(Vec::new())?,
            ..pivot.clone()
        };

        let asked = Asked {
            by: timeline.clone(),
            what: What::FirstAndLastDay,
        };
        let plan = self.plan_of(&summed_up).ok()?;
        let cache = self.calculated(memory, asked, pivot, plan).cache.as_ref()?;
        match (cache.grand_value(0), cache.grand_value(1)) {
            (Value::Number(first), Value::Number(last)) => Some((first, last)),
            _ => None,
        }
    }

    fn on_demand_object(&self, key: &ObjectKey) -> Option<&OnDemandObject> {
        self.document().objects().object(key)?.on_demand()
    }

    /// The first pivot that is still there, and its field.
    fn filtered_by<'s>(
        &'s self,
        connections: &'s SlicerConnections,
    ) -> Option<(&'s DocumentPivot, &'s PivotFieldId)> {
        connections.as_slice().iter().find_map(|connection| {
            let pivot = self.pivot_of_document(connection.pivot_id.as_str())?;
            Some((pivot, &connection.field_id))
        })
    }

    /// Brings it up to date by the same comparison as `pivot` itself, which has the same source.
    fn calculated<'m>(
        &self,
        memory: &'m mut PivotMemory,
        asked: Asked,
        pivot: &DocumentPivot,
        plan: PivotPlan,
    ) -> &'m PivotCalculation {
        let now = values_revision();
        let found = memory.kept.iter().position(|kept| kept.asked == asked);
        let place = found.unwrap_or_else(|| {
            memory.kept.push(Kept {
                asked,
                calculation: PivotCalculation::new(Rc::new(PivotPlan::nothing())),
                values_revision: now,
            });
            memory.kept.len() - 1
        });
        let Kept {
            calculation,
            values_revision: calculated_at,
            ..
        } = &mut memory.kept[place];

        if *calculation.plan != plan {
            calculation.plan = Rc::new(plan);
        }
        if *calculated_at != now {
            let in_cells = self.pivot_in_cells(pivot.id.as_str());
            let own = in_cells.filter(|found| found.calculation.pending.is_empty());
            match own.and_then(|found| found.recent.since(*calculated_at)) {
                Some(rows) => calculation.pending.rows.extend(rows),
                None => calculation.pending.rebuild = true,
            }
        }
        let model = OnceCell::new();
        match self.out_of_date(calculation, &model) {
            None => {}
            Some(OutOfDate::RowFilters) => calculation.filter_again(),
            Some(OutOfDate::Everything) => self.begin_anew(calculation, None, &model),
        }

        *calculated_at = now;
        if !calculation.pending.is_empty() {
            let (refreshed, awaited) =
                AwaitedModules::of(|| refresh_cache(self.model_rows(), calculation));
            calculation.awaited = awaited;
            calculation.error = refreshed.err();
            calculation.pending.clear();
        }
        calculation
    }
}

fn only(filter: &PivotFieldFilter) -> Option<PivotFilters> {
    PivotFilters::new(vec![filter.clone()])
}

/// `with_rows` are some of `items`, in the same order. `own_plan` has the filter that the slicer
/// sets.
fn slicer_items_of(
    items: Vec<PivotChartItem>,
    with_rows: Option<Vec<PivotChartItem>>,
    own_plan: Option<&PivotPlan>,
) -> Vec<SlicerItem> {
    let mut left = with_rows.map(|found| found.into_iter().peekable());
    let kept_by = own_plan.and_then(|plan| plan.definition.filters.first());
    let mut folded = String::new();

    let shown = items.into_iter().filter_map(|mut listed| {
        let has_rows = left.as_mut().is_none_or(|rows| {
            let is_next = |next: &PivotChartItem| next.items == listed.items;
            rows.next_if(is_next).is_some()
        });
        let item = listed.items.pop()?;
        let is_kept = kept_by.is_none_or(|filter| filter.keeps(&item, &mut folded));
        Some(SlicerItem {
            item,
            label: listed.labels.pop()?,
            is_kept,
            has_rows,
        })
    });
    shown.collect()
}
