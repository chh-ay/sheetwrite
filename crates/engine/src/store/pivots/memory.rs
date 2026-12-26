//! What a slicer, a timeline or a dashboard shows. It isn't in any cell, so it's calculated when a
//! reader asks, and the reader keeps the calculation for its next question. The workbook knows
//! nothing of it.

use std::cell::OnceCell;
use std::rc::Rc;

use sheetwrite_document::{
    ItemsWithoutData, ListOrder, ObjectKey, ObjectType, OnDemandObject, Pivot as DocumentPivot,
    PivotAggregation, PivotAxes, PivotAxis, PivotFieldFilter, PivotFieldId, PivotFieldSummary,
    PivotFilters, PivotValue, PivotValueId, PivotValueSource, PivotValues, SlicerConnections,
};

use super::built_from::{OutOfDate, PivotPlan};
use super::refresh::refresh_cache;
use super::source::SourceRect;
use super::PivotCalculation;
use crate::cells::values_revision;
use crate::families::AwaitedModules;
use crate::pivot::PivotChartItem;
use crate::store::CellStore;
use crate::types::Value;

/// Belongs to one reader of one workbook, such as a grid.
#[derive(Default)]
pub struct PivotMemory {
    kept: Vec<Kept>,
    /// Of the objects that can ask, when the ones that are gone were dropped.
    askers_revision: u64,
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
    /// Every change of the cells up to this revision is in it.
    known_until: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum What {
    Items,
    /// Only those with rows under the pivot's other filters.
    ItemsWithRows,
    FirstAndLastDay,
    /// The cells of a pivot, a chart or a measure.
    Content,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Asked {
    pub(super) by: ObjectKey,
    pub(super) what: What,
}

/// What a slicer lists, on a sheet or on a dashboard, and what one picks from to filter a pivot.
pub(super) struct ListedField<'s> {
    pub(super) by: &'s ObjectKey,
    pub(super) field: &'s PivotFieldId,
    pub(super) is_descending: bool,
    pub(super) without_data: Option<ItemsWithoutData>,
    /// The filter that the slicer itself sets.
    pub(super) own_filter: Option<&'s PivotFieldFilter>,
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
        let filters = pivot.filters.as_slice().iter();
        let others = filters.filter(|filter| filter.field_id != *field);
        let under_others = DocumentPivot {
            filters: PivotFilters::new(others.cloned().collect())?,
            ..pivot.clone()
        };

        let listed = ListedField {
            by: slicer,
            field,
            is_descending: settings.is_descending,
            without_data: settings.items_without_data,
            own_filter: pivot.filters.get(field),
        };
        self.listed_items(&listed, pivot, &under_others, memory)
    }

    /// Of `pivot` without its filters. `under_others` is the same one with the filters that decide
    /// which items have rows.
    pub(super) fn listed_items(
        &self,
        listed: &ListedField<'_>,
        pivot: &DocumentPivot,
        under_others: &DocumentPivot,
        memory: &mut PivotMemory,
    ) -> Option<Vec<SlicerItem>> {
        let plan_of = |filtered: &DocumentPivot, filters: PivotFilters| {
            let lists_field = DocumentPivot {
                axes: PivotAxes {
                    report_filters: PivotAxis::new(Vec::new())?,
                    rows: PivotAxis::new(vec![listed.field.clone()])?,
                    columns: PivotAxis::new(Vec::new())?,
                },
                values: PivotValues::new(Vec::new())?,
                filters,
                ..filtered.clone()
            };
            let mut plan = self.plan_of(&lists_field).ok()?;
            plan.definition.sort_items(listed.is_descending);
            Some(plan)
        };
        let mut items_of = |what: What, plan: PivotPlan| {
            let by = listed.by.clone();
            let kept = self.calculated(memory, Asked { by, what }, plan);
            kept.cache.as_ref()?.row_items().ok()
        };

        let items = items_of(What::Items, plan_of(pivot, PivotFilters::new(Vec::new())?)?)?;
        let with_rows = match listed.without_data {
            Some(ItemsWithoutData::Shown) => None,
            Some(ItemsWithoutData::Hidden) | None => {
                let plan = plan_of(under_others, under_others.filters.clone())?;
                Some(items_of(What::ItemsWithRows, plan)?)
            }
        };

        let own_filter = listed.own_filter;
        let own_plan = own_filter.and_then(|filter| plan_of(pivot, only(filter)?));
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
        let cache = self.calculated(memory, asked, plan).cache.as_ref()?;
        match (cache.grand_value(0), cache.grand_value(1)) {
            (Value::Number(first), Value::Number(last)) => Some((first, last)),
            _ => None,
        }
    }

    pub(super) fn on_demand_object(&self, key: &ObjectKey) -> Option<&OnDemandObject> {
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

    /// Brings it up to date by the same comparison as a pivot in cells.
    pub(super) fn calculated<'m>(
        &self,
        memory: &'m mut PivotMemory,
        asked: Asked,
        plan: PivotPlan,
    ) -> &'m PivotCalculation {
        self.forget_removed(memory);
        let now = values_revision();
        let found = memory.kept.iter().position(|kept| kept.asked == asked);
        let place = found.unwrap_or_else(|| {
            memory.kept.push(Kept {
                asked,
                calculation: PivotCalculation::new(Rc::new(PivotPlan::nothing())),
                known_until: now,
            });
            memory.kept.len() - 1
        });
        let Kept {
            calculation,
            known_until,
            ..
        } = &mut memory.kept[place];

        if *calculation.plan != plan {
            calculation.plan = Rc::new(plan);
        }
        if *known_until != now {
            let recent = self.recent_rows_of(calculation, *known_until);
            if let Some((rows, until)) = recent {
                calculation.pending.rows.extend(rows);
                *known_until = until.max(*known_until);
            } else {
                calculation.pending.rebuild |= !self.is_up_to_date(calculation, *known_until);
                *known_until = now;
            }
        }
        let model = OnceCell::new();
        match self.out_of_date(calculation, &model) {
            None => {}
            Some(OutOfDate::RowFilters) => calculation.filter_again(),
            Some(OutOfDate::Everything) => self.begin_anew(calculation, None, &model),
        }

        if !calculation.pending.is_empty() {
            if calculation.pending.rebuild {
                *known_until = now;
            }
            let (_, awaited) = AwaitedModules::of(|| refresh_cache(self.model_rows(), calculation));
            calculation.awaited = awaited;
            calculation.pending.clear();
        }
        calculation
    }

    fn forget_removed(&self, memory: &mut PivotMemory) {
        let objects = self.document().objects();
        let revision = objects.revision_of_types(|object_type| {
            matches!(
                object_type,
                ObjectType::DashboardItem
                    | ObjectType::Pivot
                    | ObjectType::Slicer
                    | ObjectType::Timeline
            )
        });
        if memory.askers_revision != revision {
            memory.askers_revision = revision;
            memory
                .kept
                .retain(|kept| objects.object(&kept.asked.by).is_some());
        }
    }

    /// The rows of its source that have changed since, and until when they are known: a pivot in
    /// cells that reads the same table has noted them. `None` when it has to be read whole.
    fn recent_rows_of(
        &self,
        calculation: &PivotCalculation,
        since: u64,
    ) -> Option<(impl Iterator<Item = u32> + '_, u64)> {
        let source = calculation.source?;
        let mut others = calculation.related.iter().flat_map(|rects| rects.iter());
        if !others.all(|rect| *rect == source || self.is_unchanged(*rect, since)) {
            return None;
        }

        let mut pivots = self.pivots.as_deref()?.sheets.values().flatten();
        let in_cells = pivots.find(|pivot| {
            pivot.calculation.pending.is_empty() && pivot.calculation.source == Some(source)
        })?;
        let rows = in_cells.recent.since(since)?;
        Some((rows, in_cells.recent.known_until()))
    }

    fn is_up_to_date(&self, calculation: &PivotCalculation, since: u64) -> bool {
        let related = calculation.related.iter().flat_map(|rects| rects.iter());
        let mut read = calculation.source.iter().chain(related);
        calculation.source.is_some() && read.all(|rect| self.is_unchanged(*rect, since))
    }

    /// Also when other cells of its sheet have changed, it counts as changed.
    fn is_unchanged(&self, rect: SourceRect, since: u64) -> bool {
        self.sheets[rect.sheet].cells.changed_at() <= since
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
