//! What the items of a dashboard show. Each slicer filters every item that reads its table over
//! relationships, so an item shows the document's pivot with these filters added.

use sheetwrite_base::CellPos;
use sheetwrite_document::{
    ChartData, DashboardContent, DashboardItem, DashboardMeasure, DashboardSlicer, ModelColumn,
    ObjectId, ObjectKey, ObjectScope, ObjectType, OnDemandObject, Pivot as DocumentPivot,
    PivotAxes, PivotAxis, PivotCaption, PivotField, PivotFieldFilter, PivotFieldId,
    PivotFieldLayout, PivotFieldSource, PivotFields, PivotFilters, PivotItems, PivotSource,
    PivotValues, SheetCell,
};

use super::memory::{Asked, ListedField, PivotMemory, SlicerItem, What};
use super::{PivotCalculation, SourceRef};
use crate::pivot::{LayoutFor, PivotChartData};
use crate::store::measures::measure_of_kept_rows;
use crate::store::model_layout::{pivot_layout, LaidOutPivot};
use crate::store::model_source::model_routes;
use crate::store::CellStore;
use crate::types::Value;

/// What a viewer has chosen in a slicer without changing the workbook. It counts in place of what
/// the slicer keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardChoice {
    pub item_id: ObjectId,
    /// `None` keeps every value.
    pub kept_values: Option<PivotItems>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShownDashboardItem {
    Pivot(PivotCells),
    Chart(PivotChartData),
    Slicer(Vec<SlicerItem>),
    Measure(Value),
}

/// The whole output of a pivot that stands in no cells.
#[derive(Clone, Debug, PartialEq)]
pub struct PivotCells {
    pub row_count: usize,
    pub column_count: usize,
    pub header_row_count: usize,
    pub label_column_count: usize,
    /// One for each report filter, and a blank one below them. They are among the header rows.
    pub report_filter_row_count: usize,
    /// Row by row.
    pub values: Vec<Value>,
}

/// A slicer that leaves something out.
struct SetFilter<'s> {
    item_id: &'s ObjectId,
    column: &'s ModelColumn,
    kept: &'s PivotItems,
}

impl CellStore {
    /// `None` when there is no such item, when it names something that isn't there, or for a chart
    /// over cells, which no slicer filters.
    pub fn dashboard_item(
        &self,
        item: &ObjectKey,
        choices: &[DashboardChoice],
        memory: &mut PivotMemory,
    ) -> Option<ShownDashboardItem> {
        let OnDemandObject::DashboardItem(found) = self.on_demand_object(item)? else {
            return None;
        };
        let filters = self.filters_on(&item.scope, choices);

        match &found.content {
            DashboardContent::Pivot(id) => {
                let pivot = self.pivot_of_document(id.as_str())?;
                let calculation = self.content_of(item, pivot, &filters, memory)?;
                self.cells_of(calculation).map(ShownDashboardItem::Pivot)
            }
            DashboardContent::Chart(id) => {
                let chart = ObjectKey {
                    scope: item.scope.clone(),
                    object_type: ObjectType::Chart,
                    id: id.clone(),
                };
                self.dashboard_chart(item, &chart, &filters, memory)
                    .map(ShownDashboardItem::Chart)
            }
            DashboardContent::Slicer(slicer) => self
                .dashboard_slicer(item, slicer, &filters, memory)
                .map(ShownDashboardItem::Slicer),
            DashboardContent::Measure(measure) => self
                .dashboard_measure(item, measure, &filters, memory)
                .map(ShownDashboardItem::Measure),
        }
    }

    fn filters_on<'s>(
        &'s self,
        dashboard: &ObjectScope,
        choices: &'s [DashboardChoice],
    ) -> Vec<SetFilter<'s>> {
        let filters = self.items_on(dashboard).filter_map(|item| {
            let DashboardContent::Slicer(slicer) = &item.content else {
                return None;
            };
            let kept = kept_values(&item.id, slicer, choices)?;
            Some(SetFilter {
                item_id: &item.id,
                column: &slicer.column,
                kept,
            })
        });
        filters.collect()
    }

    fn content_of<'m>(
        &self,
        item: &ObjectKey,
        pivot: &DocumentPivot,
        filters: &[SetFilter<'_>],
        memory: &'m mut PivotMemory,
    ) -> Option<&'m PivotCalculation> {
        let filtered = self.with_filters(pivot.clone(), filters.iter())?;
        let asked = Asked {
            by: item.clone(),
            what: What::Content,
        };
        Some(self.calculated(memory, asked, self.plan_of(&filtered).ok()?))
    }

    fn cells_of(&self, calculation: &PivotCalculation) -> Option<PivotCells> {
        let cache = calculation.cache.as_ref()?;
        let source = &calculation.built_from.plan.source;
        let laid_out = pivot_layout(self.model_rows(), cache, source, LayoutFor::Cells).ok()?;
        let LaidOutPivot { layout, measures } = laid_out;

        let mut values: Vec<_> = (0..layout.rows * layout.columns)
            .map(|offset| cache.cell(&layout, offset))
            .collect();
        for measure in measures {
            values[measure.offset] = measure.value;
        }
        Some(PivotCells {
            row_count: layout.rows,
            column_count: layout.columns,
            header_row_count: layout.header_rows,
            label_column_count: layout.label_cols,
            report_filter_row_count: layout.page_rows,
            values,
        })
    }

    fn dashboard_chart(
        &self,
        item: &ObjectKey,
        chart: &ObjectKey,
        filters: &[SetFilter<'_>],
        memory: &mut PivotMemory,
    ) -> Option<PivotChartData> {
        let OnDemandObject::Chart(settings) = self.on_demand_object(chart)? else {
            return None;
        };
        let ChartData::Pivot(drawn) = &settings.data else {
            return None;
        };

        let pivot = self.pivot_of_document(drawn.pivot_id.as_str())?;
        let calculation = self.content_of(item, pivot, filters, memory)?;
        let is_plotted = |place: usize| {
            drawn.value_fields.as_ref().is_none_or(|chosen| {
                let mut places = chosen.as_slice().iter();
                places.any(|field| usize::from(field.get()) == place)
            })
        };
        let source = &calculation.built_from.plan.source;
        self.chart_data_of(calculation.cache.as_ref()?, source, is_plotted)
    }

    /// All measures over one table see the same rows, so they share a calculation: a pivot that
    /// shows nothing.
    fn dashboard_measure(
        &self,
        item: &ObjectKey,
        shown: &DashboardMeasure,
        filters: &[SetFilter<'_>],
        memory: &mut PivotMemory,
    ) -> Option<Value> {
        let table_id = self.table_of_measure(shown)?;
        let owner = ObjectKey {
            id: self.first_measure_over(&item.scope, table_id)?.clone(),
            ..item.clone()
        };
        let without_values = pivot_over(PivotSource::Model(table_id.clone()), item, None)?;

        let calculation = self.content_of(&owner, &without_values, filters, memory)?;
        let SourceRef::Model { table, fields } = &calculation.built_from.plan.source else {
            return None;
        };
        let cache = calculation.cache.as_ref()?;
        let id = shown.measure_id.as_str();
        Some(measure_of_kept_rows(
            self.model_rows(),
            cache,
            table,
            fields,
            id,
        ))
    }

    fn table_of_measure(&self, shown: &DashboardMeasure) -> Option<&ObjectId> {
        let measure = self.model_rows().measure(shown.measure_id.as_str())?;
        Some(&measure.table_id)
    }

    fn first_measure_over(&self, dashboard: &ObjectScope, table: &ObjectId) -> Option<&ObjectId> {
        let found = self.items_on(dashboard).find(|item| {
            let DashboardContent::Measure(shown) = &item.content else {
                return false;
            };
            self.table_of_measure(shown) == Some(table)
        });
        found.map(|item| &item.id)
    }

    fn items_on(&self, dashboard: &ObjectScope) -> impl Iterator<Item = &DashboardItem> {
        let objects = self.document().objects();
        let items = objects.iter(dashboard, ObjectType::DashboardItem);
        items.filter_map(|object| {
            let OnDemandObject::DashboardItem(item) = object.on_demand()? else {
                return None;
            };
            Some(&**item)
        })
    }

    fn dashboard_slicer(
        &self,
        item: &ObjectKey,
        slicer: &DashboardSlicer,
        filters: &[SetFilter<'_>],
        memory: &mut PivotMemory,
    ) -> Option<Vec<SlicerItem>> {
        let ModelColumn {
            table_id,
            column_id,
        } = &slicer.column;
        let listed = PivotFieldId::new("listed")?;
        let field = field_of(
            listed.clone(),
            PivotFieldSource::TableColumn(column_id.clone()),
        );
        let all = pivot_over(PivotSource::Table(table_id.clone()), item, Some(field))?;

        let others = filters.iter().filter(|other| *other.item_id != item.id);
        let under_others = self.with_filters(all.clone(), others)?;
        let own = filters.iter().find(|filter| *filter.item_id == item.id);
        let own_filter = own.map(|filter| kept_on(listed.clone(), filter.kept));
        let listed_field = ListedField {
            by: item,
            field: &listed,
            is_descending: false,
            without_data: slicer.items_without_data,
            own_filter: own_filter.as_ref(),
        };
        self.listed_items(&listed_field, &all, &under_others, memory)
    }

    /// Leaves out those whose table `pivot` doesn't reach.
    fn with_filters<'s>(
        &self,
        pivot: DocumentPivot,
        filters: impl Iterator<Item = &'s SetFilter<'s>>,
    ) -> Option<DocumentPivot> {
        let (PivotSource::Table(base) | PivotSource::Model(base)) = pivot.source.clone() else {
            return Some(pivot);
        };

        let rows = self.model_rows();
        let routes = model_routes(&rows, base.as_str());
        let mut filtered = pivot;
        for filter in filters {
            let table = filter.column.table_id.as_str();
            if routes.iter().any(|(reached, ..)| *reached == table) {
                filtered = with_filter(filtered, filter)?;
            }
        }
        Some(filtered)
    }
}

fn kept_values<'s>(
    id: &ObjectId,
    slicer: &'s DashboardSlicer,
    choices: &'s [DashboardChoice],
) -> Option<&'s PivotItems> {
    let own = choices.iter().find(|choice| choice.item_id == *id);
    own.map_or(&slicer.kept_values, |choice| &choice.kept_values)
        .as_ref()
}

/// It gets a field of its own, so that a filter which the pivot already has on the column counts,
/// too.
fn with_filter(pivot: DocumentPivot, filter: &SetFilter<'_>) -> Option<DocumentPivot> {
    let ModelColumn {
        table_id,
        column_id,
    } = filter.column;
    let is_own_column = matches!(&pivot.source, PivotSource::Table(base) if base == table_id);
    let (unfiltered, source) = if is_own_column {
        (pivot, PivotFieldSource::TableColumn(column_id.clone()))
    } else {
        let source = PivotFieldSource::ModelColumn(filter.column.clone());
        (over_model(pivot)?, source)
    };

    let id = (0..)
        .filter_map(|number: usize| PivotFieldId::new(&format!("slicer {number}")))
        .find(|id| unfiltered.fields.get(id).is_none())?;
    let mut fields = unfiltered.fields.as_slice().to_vec();
    fields.push(field_of(id.clone(), source));
    let mut filters = unfiltered.filters.as_slice().to_vec();
    filters.push(kept_on(id, filter.kept));
    Some(DocumentPivot {
        fields: PivotFields::new(fields)?,
        filters: PivotFilters::new(filters)?,
        ..unfiltered
    })
}

/// Other tables are only reached from there.
fn over_model(pivot: DocumentPivot) -> Option<DocumentPivot> {
    let PivotSource::Table(base) = &pivot.source else {
        return Some(pivot);
    };
    let fields = pivot.fields.as_slice().iter().map(|field| {
        let PivotFieldSource::TableColumn(column_id) = &field.source else {
            return field.clone();
        };
        PivotField {
            source: PivotFieldSource::ModelColumn(ModelColumn {
                table_id: base.clone(),
                column_id: column_id.clone(),
            }),
            ..field.clone()
        }
    });

    Some(DocumentPivot {
        source: PivotSource::Model(base.clone()),
        fields: PivotFields::new(fields.collect())?,
        ..pivot
    })
}

fn kept_on(field_id: PivotFieldId, kept: &PivotItems) -> PivotFieldFilter {
    PivotFieldFilter {
        field_id,
        kept_items: Some(kept.clone()),
        kept_dates: None,
        by_label: None,
        by_value: None,
    }
}

const fn field_of(id: PivotFieldId, source: PivotFieldSource) -> PivotField {
    PivotField {
        id,
        source,
        caption: None,
        sort: None,
        item_order: None,
        item_names: None,
        collapsed_items: None,
        layout: PivotFieldLayout {
            form: None,
            subtotals: None,
            repeats_labels: None,
            has_blank_line_after_items: None,
            has_page_break_after_items: false,
        },
    }
}

/// It shows nothing yet, and never stands in cells.
fn pivot_over(
    source: PivotSource,
    item: &ObjectKey,
    field: Option<PivotField>,
) -> Option<DocumentPivot> {
    let ObjectScope::Sheet(sheet_id) = &item.scope else {
        return None;
    };
    let nowhere = || PivotAxis::new(Vec::new());

    Some(DocumentPivot {
        id: item.id.clone(),
        name: PivotCaption::new("dashboard")?,
        source,
        start_cell: SheetCell {
            sheet_id: sheet_id.clone(),
            cell: CellPos::A1,
        },
        fields: PivotFields::new(field.into_iter().collect())?,
        filters: PivotFilters::new(Vec::new())?,
        axes: PivotAxes {
            report_filters: nowhere()?,
            rows: nowhere()?,
            columns: nowhere()?,
        },
        values: PivotValues::new(Vec::new())?,
        form: None,
        subtotals: None,
        repeats_labels: false,
        has_blank_line_after_items: false,
        indent: None,
        has_values_on_rows: false,
        values_position: None,
        hides_grand_total_row: false,
        hides_grand_total_column: false,
        hides_field_headers: false,
        hides_expand_buttons: false,
        row_header: None,
        column_header: None,
        empty_text: None,
        error_text: None,
        keeps_column_widths: false,
        resets_formats: false,
        hides_details: false,
        style: None,
    })
}
