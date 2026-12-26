//! The fields of a pivot. A file names a field by its place in the cache, and an item by its place
//! among the items of its field.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeSet;

use rustc_hash::FxHashSet;
use sheetwrite_base::{compare_texts, name_key};
use sheetwrite_document::{
    PivotCalculation, PivotCaption, PivotCollapsedItems, PivotField, PivotFieldId,
    PivotFieldLayout, PivotFieldSource, PivotFormula, PivotGroup, PivotItemName, PivotItemNames,
    PivotItems, PivotSort, PivotValueSort, PivotValues, ScalarValue,
};

use super::groupings::{own_caption, read_grouping, GroupedField, ItemValues};
use super::layout::{FieldPlace, SharedLayout};
use super::Read;
use crate::pivots::cache::{CacheField, FieldGroup, FileCache, FileItem};
use crate::pivots::table::{AxisPlace, FileTable, TableField, TableItem};
use crate::pivots::{PivotObstacle, SortType};

pub(super) struct FilePivotFields<'f> {
    pub table: &'f FileTable,
    pub fields: Vec<FileField<'f>>,
    /// Those of the document, without what the table says of them.
    sources: Vec<PivotField>,
}

pub(super) struct FileField<'f> {
    pub name: &'f str,
    /// Of a grouped column its groups, `None` for a field that calculates.
    on_axis: Option<PivotFieldId>,
    /// Of a grouped column the column itself.
    pub in_values: PivotFieldId,
    items: Cow<'f, [FileItem]>,
}

/// A field that can stand on an axis.
pub(super) struct AxisField<'f> {
    pub id: &'f PivotFieldId,
    pub in_table: &'f TableField,
    items: &'f [FileItem],
}

/// Gives each field an id of its own, from its name.
#[derive(Default)]
struct FieldIds(FxHashSet<String>);

impl FieldIds {
    fn make(&mut self, name: &str) -> Read<PivotFieldId> {
        let free = numbered(name, |candidate| self.0.contains(&name_key(candidate)));
        self.0.insert(name_key(&free));
        PivotFieldId::new(&free).ok_or(PivotObstacle::OtherFields)
    }
}

/// `name`, or `name2` and so on while it is taken, as Excel does it.
pub(super) fn numbered(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut free = name.to_owned();
    let mut number = 2_u32;
    while is_taken(&free) {
        free = format!("{name}{number}");
        number += 1;
    }

    free
}

/// Collects the fields while the cache is read from front to back.
struct Collector<'f> {
    cache: &'f FileCache,
    ids: FieldIds,
    column_ids: Vec<PivotFieldId>,
    sources: Vec<PivotField>,
}

impl<'f> Collector<'f> {
    fn field(&mut self, place: usize) -> Read<FileField<'f>> {
        let field = &self.cache.fields[place];
        let column_id = self.column_ids.get(place).cloned();
        if field.is_in_source != column_id.is_some() {
            return Err(PivotObstacle::OtherFields);
        }

        let grouping = field.group.as_ref().filter(|group| group.is_grouping());
        let (on_axis, in_values, items) = match (&field.formula, grouping, column_id) {
            (Some(_), _, Some(_)) => return Err(PivotObstacle::OtherFields),
            (Some(formula), _, None) => (
                None,
                self.add_calculated(field, formula)?,
                Vec::new().into(),
            ),
            (None, Some(group), column) => {
                let (id, items) = self.add_group(place, group)?;
                (Some(id.clone()), column.unwrap_or(id), items.into())
            }
            (None, None, Some(id)) => (Some(id.clone()), id, field.items.as_slice().into()),
            (None, None, None) => return Err(PivotObstacle::UnknownGrouping),
        };
        Ok(FileField {
            name: &field.name,
            on_axis,
            in_values,
            items,
        })
    }

    fn add_calculated(&mut self, field: &CacheField, formula: &str) -> Read<PivotFieldId> {
        let calculation = PivotCaption::new(&field.name)
            .zip(PivotFormula::new(&format!("={formula}")))
            .map(|(name, text)| PivotCalculation {
                name,
                formula: text,
            });
        let source = calculation.ok_or(PivotObstacle::OtherFields)?;
        let id = self.ids.make(&field.name)?;
        let own = plain_field(id.clone(), PivotFieldSource::Calculation(source));
        self.sources.push(own);
        Ok(id)
    }

    fn add_group(&mut self, place: usize, group: &FieldGroup) -> Read<(PivotFieldId, ItemValues)> {
        let base = group.base.unwrap_or(place);
        let base_id = self.column_ids.get(base);
        // A column can only group itself.
        let is_column = place < self.column_ids.len();
        let field_id = base_id
            .filter(|_| !is_column || base == place)
            .ok_or(PivotObstacle::GroupedGroup)?
            .clone();

        let GroupedField { grouping, items } =
            read_grouping(group, &self.cache.fields[base].items)?;
        let caption = own_caption(self.cache, place, base, &grouping);
        let id = self.ids.make(&self.cache.fields[place].name)?;
        let source = PivotFieldSource::Group(PivotGroup { field_id, grouping });
        self.sources.push(PivotField {
            caption,
            ..plain_field(id.clone(), source)
        });
        Ok((id, items))
    }
}

impl<'f> FilePivotFields<'f> {
    pub(super) fn new(
        table: &'f FileTable,
        cache: &'f FileCache,
        columns: &[PivotFieldSource],
    ) -> Read<Self> {
        if cache.fields.len() < columns.len() {
            return Err(PivotObstacle::OtherFields);
        }

        let mut collector = Collector {
            cache,
            ids: FieldIds::default(),
            column_ids: Vec::with_capacity(columns.len()),
            sources: Vec::with_capacity(cache.fields.len()),
        };
        // All columns come first, because a group can name one that follows it.
        for (field, source) in cache.fields.iter().zip(columns) {
            let id = collector.ids.make(&field.name)?;
            collector
                .sources
                .push(plain_field(id.clone(), source.clone()));
            collector.column_ids.push(id);
        }

        let places = 0..cache.fields.len();
        let fields = places
            .map(|place| collector.field(place))
            .collect::<Read<_>>()?;
        Ok(Self {
            table,
            fields,
            sources: collector.sources,
        })
    }

    pub(super) fn on_axis(&self, place: Option<usize>) -> Read<AxisField<'_>> {
        let known = place.and_then(|at| self.fields.get(at).zip(self.table.fields.get(at)));
        let (field, in_table) = known.ok_or(PivotObstacle::MissingField)?;
        let id = field.on_axis.as_ref();
        Ok(AxisField {
            id: id.ok_or(PivotObstacle::CalculatedFieldOnAxis)?,
            in_table,
            items: &field.items,
        })
    }

    fn fields_on(&self, axis: &[AxisPlace]) -> Read<Vec<AxisField<'_>>> {
        let places = axis.iter().filter_map(|place| match place {
            AxisPlace::Values => None,
            AxisPlace::Field(field) => Some(*field),
        });
        places.map(|place| self.on_axis(place)).collect()
    }

    /// Those of rows, columns and report filters.
    pub(super) fn shown_fields(&self) -> Read<Vec<AxisField<'_>>> {
        let mut shown = self.fields_on(&self.table.rows)?;
        shown.extend(self.fields_on(&self.table.columns)?);
        for filter in &self.table.report_filters {
            shown.push(self.on_axis(filter.field)?);
        }

        Ok(shown)
    }

    /// The fields of the document with what the table says of each.
    pub(super) fn with_settings(&self, values: &PivotValues) -> Read<Vec<PivotField>> {
        let shared = SharedLayout::of(self.table);
        let (rows, columns) = (&self.table.rows, &self.table.columns);
        let mut settings = self.sources.clone();
        for (axis, other_axis, is_on_rows) in [(rows, columns, true), (columns, rows, false)] {
            let mut fields = self.fields_on(axis)?.into_iter().peekable();
            while let Some(field) = fields.next() {
                field.check_items()?;
                let place = FieldPlace {
                    is_on_rows,
                    has_inner_fields: fields.peek().is_some(),
                };
                let own = own_field(&mut settings, field.id)?;
                own.sort = self.sort_of(&field, other_axis, values)?;
                own.item_order = field.item_order()?;
                own.item_names = field.item_names()?;
                own.collapsed_items = field.collapsed_items()?;
                own.layout = shared.own_layout_of(field.in_table, place);
            }
        }

        for filter in &self.table.report_filters {
            let field = self.on_axis(filter.field)?;
            let place = FieldPlace {
                is_on_rows: false,
                has_inner_fields: false,
            };
            own_field(&mut settings, field.id)?.layout =
                shared.own_layout_of(field.in_table, place);
        }
        for field in self.shown_fields()? {
            if let Some(caption) = &field.in_table.caption {
                own_field(&mut settings, field.id)?.caption = PivotCaption::new(caption);
            }
        }
        Ok(settings)
    }

    fn sort_of(
        &self,
        field: &AxisField<'_>,
        other_axis: &[AxisPlace],
        values: &PivotValues,
    ) -> Read<Option<PivotSort>> {
        let is_descending = field.in_table.sort == Some(SortType::Descending);
        let Some(scope) = &field.in_table.sort_scope else {
            return Ok(is_descending.then_some(PivotSort {
                is_descending,
                by_value: None,
            }));
        };

        let unknown = PivotObstacle::UnknownSort;
        let item_named = |wanted: AxisPlace| {
            let named = scope.iter().find(|named| named.field == wanted);
            named.map(|found| found.item)
        };
        let value_place = item_named(AxisPlace::Values).flatten().ok_or(unknown)?;
        let value = values.as_slice().get(value_place).ok_or(unknown)?;

        // The items of the other axis, outermost first. It can stop at any of them.
        let mut path = Vec::new();
        for place in other_axis {
            let AxisPlace::Field(other) = *place else {
                continue;
            };
            let Some(item) = item_named(*place) else {
                break;
            };
            let found = self.on_axis(other)?.item_at(item.ok_or(unknown)?).cloned();
            path.push(found.ok_or(unknown)?);
        }
        if path.len() + 1 != scope.len() {
            return Err(unknown);
        }

        let has_path = !path.is_empty();
        Ok(Some(PivotSort {
            is_descending,
            by_value: Some(PivotValueSort {
                value_id: value.id.clone(),
                other_axis_item: has_path.then(|| items(path)).transpose()?,
            }),
        }))
    }
}

impl<'f> AxisField<'f> {
    fn check_items(&self) -> Read<()> {
        let mut listed = self.in_table.items.iter();
        if self.in_table.has_custom_subtotals || listed.any(|item| item.is_custom_total) {
            return Err(PivotObstacle::CustomSubtotals);
        }
        if self.in_table.shows_items_without_data {
            return Err(PivotObstacle::ItemsWithoutData);
        }

        Ok(())
    }

    /// Without the subtotals.
    pub(super) fn table_items(&self) -> impl Iterator<Item = &'f TableItem> {
        self.in_table.items.iter().filter(|item| !item.is_total)
    }

    pub(super) fn value_of(&self, item: &TableItem) -> Option<&'f ScalarValue> {
        self.items.get(item.place?)?.as_ref()
    }

    /// The item at `place` among those that the table lists.
    pub(super) fn item_at(&self, place: usize) -> Option<&'f ScalarValue> {
        self.value_of(self.table_items().nth(place)?)
    }

    /// `None` where it is the ascending one, which the field has anyway.
    fn item_order(&self) -> Read<Option<PivotItems>> {
        if self.in_table.sort.is_some() || self.in_table.sort_scope.is_some() {
            return Ok(None);
        }

        let order = self.values_of(self.table_items())?;
        let is_ascending = order.is_sorted_by(|one, other| compare(one, other).is_le());
        (!is_ascending).then(|| items(order)).transpose()
    }

    fn item_names(&self) -> Read<Option<PivotItemNames>> {
        let mut names = Vec::new();
        for item in self.table_items() {
            let Some(name) = item.name.as_deref().and_then(PivotCaption::new) else {
                continue;
            };
            let value = self.value_of(item).ok_or(PivotObstacle::UnknownItem)?;
            names.push(PivotItemName {
                item: value.clone(),
                name,
            });
        }
        let has_names = !names.is_empty();
        let list = PivotItemNames::new(names).ok_or(PivotObstacle::TooLarge)?;
        Ok(has_names.then_some(list))
    }

    fn collapsed_items(&self) -> Read<Option<PivotCollapsedItems>> {
        let collapsed = self.values_of(self.table_items().filter(|item| item.is_collapsed))?;
        let has_some = !collapsed.is_empty();
        let only = has_some.then(|| items(collapsed)).transpose()?;
        Ok(only.map(PivotCollapsedItems::Only))
    }

    pub(super) fn values_of<'i>(
        &self,
        listed: impl Iterator<Item = &'i TableItem>,
    ) -> Read<Vec<ScalarValue>> {
        let values: Option<_> = listed.map(|item| self.value_of(item).cloned()).collect();
        values.ok_or(PivotObstacle::UnknownItem)
    }
}

/// The fields that the pivot uses, and those that calculate: they are there to be used.
pub(super) fn used_ones(
    mut fields: Vec<PivotField>,
    is_used: impl Fn(&PivotFieldId) -> bool,
) -> Vec<PivotField> {
    let mut used = BTreeSet::new();
    for field in &fields {
        let is_calculated = matches!(field.source, PivotFieldSource::Calculation(_));
        if !is_calculated && !is_used(&field.id) {
            continue;
        }

        used.insert(field.id.clone());
        if let PivotFieldSource::Group(group) = &field.source {
            used.insert(group.field_id.clone());
        }
    }

    fields.retain(|field| used.contains(&field.id));
    fields
}

const fn plain_field(id: PivotFieldId, source: PivotFieldSource) -> PivotField {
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

fn own_field<'s>(settings: &'s mut [PivotField], id: &PivotFieldId) -> Read<&'s mut PivotField> {
    let mut all = settings.iter_mut();
    all.find(|field| field.id == *id)
        .ok_or(PivotObstacle::MissingField)
}

pub(super) fn items(values: Vec<ScalarValue>) -> Read<PivotItems> {
    PivotItems::new(values).ok_or(PivotObstacle::TooLarge)
}

/// Excel's order of labels: numbers, texts, `FALSE` and `TRUE`, then blanks.
fn compare(one: &ScalarValue, other: &ScalarValue) -> Ordering {
    let rank = |value: &ScalarValue| match value {
        ScalarValue::Number(_) => 0_u8,
        ScalarValue::Text(_) => 1,
        ScalarValue::Logical(_) => 2,
        ScalarValue::Null => 3,
    };
    match (one, other) {
        (ScalarValue::Number(number), ScalarValue::Number(other_number)) => {
            number.cmp(other_number)
        }
        (ScalarValue::Text(text), ScalarValue::Text(other_text)) => {
            compare_texts(text.as_str(), other_text.as_str())
        }
        (ScalarValue::Logical(flag), ScalarValue::Logical(other_flag)) => flag.cmp(other_flag),
        _ => rank(one).cmp(&rank(other)),
    }
}
