//! `GETPIVOTDATA` over a pivot cache: the value cell that a data field and
//! field and item pairs name.

use super::*;

impl PivotCache {
    /// `GETPIVOTDATA`: the value cell of `data_field` in the row and column
    /// groups that `items` name. `data_field` is a value field's caption, or
    /// the source field it aggregates. Each item names a row or column field
    /// and one of its keys; the fields named on each axis must be its outer
    /// levels, so they name a group the output shows. An item may also name
    /// a report filter that shows that one item. Anything the output does
    /// not show is `#REF!`, as in Excel. Names compare without case.
    /// The cache holds no measure values, so `measure_value(offset)` reads
    /// the written output cell of a measure.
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

        let row_group = self.named_group(true, items)?;
        let col_group = self.named_group(false, items)?;
        let names = |field: &str, index: usize| {
            same_name(&field_name_ref(&self.headers[index], index), field)
        };
        for (field, item) in items {
            let on_axis = |fields: &[usize]| fields.iter().any(|&index| names(field, index));
            if on_axis(&definition.rows) || on_axis(&definition.columns) {
                continue;
            }
            let page = layout
                .pages
                .iter()
                .position(|&filter| names(field, definition.filters[filter].field))
                .ok_or(FormulaError::Ref)?;
            if !self.page_shows(layout, page, item) {
                return Err(FormulaError::Ref);
            }
        }

        let offset = layout
            .value_offset(row_group, col_group, slot)
            .ok_or(FormulaError::Ref)?;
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

    /// Whether report filter `page`, in page order, shows `item` as its one
    /// item; one that shows "(All)" or several items shows none.
    fn page_shows(&self, layout: &PivotLayout, page: usize, item: &Value) -> bool {
        let filter = &self.definition.filters[layout.pages[page]];
        if self.page_misses.get(page).copied().unwrap_or(0) == 0 || filter.keep.len() != 1 {
            return false;
        }
        same_item(&self.page_cell(layout, page, 1), item)
    }

    /// The group of the row (`on_rows`) or column axis that `items` name on
    /// its fields: the root when they name none, else the group of the named
    /// outer levels. A grouped field's item is named by its text.
    fn named_group(&self, on_rows: bool, items: &[(String, Value)]) -> Result<u32, FormulaError> {
        let (axis, fields) = if on_rows {
            (&self.row_axis, &self.definition.rows)
        } else {
            (&self.col_axis, &self.definition.columns)
        };
        let mut group = ROOT;
        let mut ended = false;
        for (level, &field) in fields.iter().enumerate() {
            let name = field_name_ref(&self.headers[field], field);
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

/// The child of `group` on `axis` whose key is `item`.
fn find_item(axis: &Axis, group: u32, item: &Value) -> Option<u32> {
    let key = key_part(item).ok()?;
    axis.find(group, key_hash(group, &key), item)
}

/// A GETPIVOTDATA item as a number: a number, or text that writes the number
/// exactly as it shows, so "2020" names the item 2020 and "2020.0" or
/// " 2020" names none (verified in Excel 16.0.20625).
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

/// Whether two GETPIVOTDATA items name the same item: text without case, a
/// number and its text ([`item_number`]), or equal logical values.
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
