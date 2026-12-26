use std::borrow::Cow;

use super::axis::{key_hash, Axis, ROOT};
use super::cache::PivotCache;
use super::group_pair::GroupPair;
use super::layout::PivotLayout;
use super::source::{field_name_ref, same_name};
use crate::eval::analysis::grouping::key_part;
use crate::float_text::NumberText;
use crate::types::{FormulaError, Value};

impl PivotCache {
    /// `data_field` is a value field's caption, or the source field it aggregates. The fields named
    /// on each axis must be its outer levels, so they name a group the output shows; an item may
    /// also name a report filter that shows that one item. Anything the output does not show is
    /// `#REF!`, as in Excel. Names compare without case. The cache holds no measure values, so
    /// `measure_value(offset)` reads the written output cell of a measure.
    pub(crate) fn data_value(
        &self,
        layout: &PivotLayout,
        data_field: &str,
        items: &[(String, Value)],
        measure_value: &dyn Fn(usize) -> Value,
    ) -> Result<Value, FormulaError> {
        let definition = &self.definition;
        let slot = (0..self.outputs.len())
            .find(|&slot| {
                let value = &self.outputs[slot];
                self.caption_is(slot, data_field)
                    || (value.measure.is_none()
                        && same_name(
                            &field_name_ref(&self.headers[value.field], value.field),
                            data_field,
                        ))
            })
            .ok_or(FormulaError::Ref)?;

        let groups = GroupPair {
            row: self.named_group(true, items)?,
            column: self.named_group(false, items)?,
        };
        let names = |field: &str, index: usize| same_name(&self.current_name(index), field);
        for (field, item) in items {
            let on_axis = |fields: &[usize]| fields.iter().any(|&index| names(field, index));
            if on_axis(&definition.rows) || on_axis(&definition.columns) {
                continue;
            }
            let page = layout
                .pages
                .iter()
                .position(|&filtered| names(field, filtered))
                .ok_or(FormulaError::Ref)?;
            if !self.page_shows(layout, page, item) {
                return Err(FormulaError::Ref);
            }
        }

        let offset = layout.value_offset(groups, slot).ok_or(FormulaError::Ref)?;
        let value = if self.outputs[slot].measure.is_some() {
            measure_value(offset)
        } else {
            self.cell(layout, offset)
        };
        // An empty value cell of a shown pair is 0 (verified in Excel 16.0.20625).
        match value {
            Value::Blank => Ok(Value::number(0.0)),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => Ok(value),
        }
    }

    /// A Custom Name replaces the field's own: Excel then no longer knows the old one (verified in
    /// Excel, 26 December 2026).
    fn current_name(&self, field: usize) -> Cow<'_, str> {
        self.custom_name(field).map_or_else(
            || field_name_ref(&self.headers[field], field),
            Cow::Borrowed,
        )
    }

    /// A filter that shows "(All)" or several items shows none.
    fn page_shows(&self, layout: &PivotLayout, page: usize, item: &Value) -> bool {
        let kept = self.items_kept_on_page(page, layout.pages[page]);
        matches!(kept, Some([_])) && same_item(&self.page_cell(layout, page, 1), item)
    }

    /// No named fields give the root. A grouped field's item is named by its text or its number,
    /// such as `Jan` or 1.
    fn named_group(&self, on_rows: bool, items: &[(String, Value)]) -> Result<u32, FormulaError> {
        let (axis, fields) = if on_rows {
            (&self.row_axis, &self.definition.rows)
        } else {
            (&self.col_axis, &self.definition.columns)
        };
        let mut group = ROOT;
        let mut ended = false;
        for (level, &field) in fields.iter().enumerate() {
            let name = self.current_name(field);
            let mut matching = items
                .iter()
                .filter(|(item_field, _)| same_name(&name, item_field));
            let Some((_, item)) = matching.next() else {
                ended = true;
                continue;
            };
            if ended || matching.any(|(_, other)| !same_item(item, other)) {
                return Err(FormulaError::Ref);
            }

            let found = if field >= self.source_width {
                self.child_shown_as(on_rows, group, level, item)
            } else {
                let number = item_number(item).filter(|_| matches!(item, Value::Text(_)));
                find_item(axis, group, item)
                    .or_else(|| find_item(axis, group, &Value::Number(number?)))
            };
            group = found.ok_or(FormulaError::Ref)?;
        }
        Ok(group)
    }
}

fn find_item(axis: &Axis, group: u32, item: &Value) -> Option<u32> {
    let key = key_part(item).ok()?;
    axis.find(group, key_hash(group, &key), item)
}

/// Text must write the number exactly as it shows: "2020" names the item 2020, "2020.0" and " 2020"
/// name none (verified in Excel 16.0.20625).
fn item_number(item: &Value) -> Option<f64> {
    match item {
        Value::Number(number) => Some(*number),
        Value::Text(text) => text
            .parse::<f64>()
            .ok()
            .filter(|number| NumberText::of(*number).as_str() == &**text),
        Value::Bool(_) | Value::Blank | Value::Error(_) => None,
    }
}

/// Text compares without case, and a number equals its text ([`item_number`]).
fn same_item(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Text(left_text), Value::Text(right_text)) => same_name(left_text, right_text),
        (Value::Bool(left_flag), Value::Bool(right_flag)) => left_flag == right_flag,
        (Value::Number(_) | Value::Text(_), Value::Number(_) | Value::Text(_)) => {
            item_number(left).is_some_and(|number| item_number(right) == Some(number))
        }
        (
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_),
            _,
        ) => false,
    }
}
