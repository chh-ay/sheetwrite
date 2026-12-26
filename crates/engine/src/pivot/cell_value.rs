//! What each cell of a pivot's output shows, in Excel's captions. `cell_path.rs` says what each
//! cell is, and `layout.rs` where it goes.

use super::axis::GRAND_TOTAL_LABEL;
use super::cache::PivotCache;
use super::filters::{caption_text, BLANK_CAPTION};
use super::group_pair::GroupPair;
use super::layout::lines::{Level, Line, LineKind, ROOT_LEVEL};
use super::layout::options::{same_item, Form};
use super::layout::PivotLayout;
use super::source::{field_name, field_name_ref, item_label, same_name};
use crate::convert::usize_from_u32;
use crate::eval::analysis::grouping::TOTAL_LABEL;
use crate::types::Value;

const CAPTION_JOIN: &str = " of ";

const ROW_LABELS_CAPTION: &str = "Row Labels";

const COLUMN_LABELS_CAPTION: &str = "Column Labels";

const ALL_ITEMS_CAPTION: &str = "(All)";
const MULTIPLE_ITEMS_CAPTION: &str = "(Multiple Items)";
const VALUES_CAPTION: &str = "Values";

impl PivotCache {
    pub(crate) fn cell(&self, layout: &PivotLayout, offset: usize) -> Value {
        #[cfg(test)]
        self.output_reads.set(self.output_reads.get() + 1);

        let (row, column) = (offset.div_euclid(layout.columns), offset % layout.columns);
        if row < layout.page_rows {
            self.page_cell(layout, row, column)
        } else if column >= layout.report_columns() {
            Value::Blank
        } else if row < layout.header_rows {
            self.header_cell(layout, row - layout.page_rows, column)
        } else {
            self.body_cell(layout, row - layout.header_rows, column)
        }
    }

    /// The row after the last filter is blank.
    pub(super) fn page_cell(&self, layout: &PivotLayout, row: usize, column: usize) -> Value {
        let Some(&field) = layout.pages.get(row) else {
            return Value::Blank;
        };
        match column {
            0 => self.field_caption(field),
            1 => match self.items_kept_on_page(row, field) {
                None => Value::text(ALL_ITEMS_CAPTION),
                Some([item]) => self.item_caption(field, item, || {
                    item_label(&self.groups, self.source_width, field, item.clone())
                }),
                Some(_) => Value::text(MULTIPLE_ITEMS_CAPTION),
            },
            _ => Value::Blank,
        }
    }

    /// Returns `None` when every row passes.
    pub(super) fn items_kept_on_page(&self, page: usize, field: usize) -> Option<&[Value]> {
        let filter = self.definition.filter_on(field)?;
        (self.page_misses[page] > 0).then_some(filter.keep.as_slice())
    }

    /// With column fields, the first row holds the one value field's caption in the corner and the
    /// column captions above the value columns; the column labels follow, one row per column level.
    /// The last header row holds the captions of the label columns.
    fn header_cell(&self, layout: &PivotLayout, row: usize, column: usize) -> Value {
        let definition = &self.definition;
        let has_columns = !definition.columns.is_empty();
        let body_header_rows = layout.header_rows - layout.page_rows;
        if column < layout.label_cols {
            if layout.label_names_value() {
                return Value::Blank;
            }

            if row == 0
                && column == 0
                && has_columns
                && !layout.values_shown_on_columns
                && self.outputs.len() == 1
            {
                return Value::text(self.value_caption(0));
            }
            if row + 1 != body_header_rows {
                return Value::Blank;
            }
            return self.row_header_caption(layout, column);
        }

        let offset = column - layout.label_cols;
        let line = layout.col_lines[offset];
        if !has_columns {
            return match line.slot().or_else(|| self.single_value_slot()) {
                Some(slot) if !layout.values_on_rows => Value::text(self.value_caption(slot)),
                Some(_) | None => Value::Blank,
            };
        }
        if row == 0 {
            return self.column_header_caption(layout, offset);
        }
        let level = layout.col_header_levels[row - 1];
        self.column_label(layout, line, level)
    }

    /// A compact column shows "Row Labels".
    fn row_header_caption(&self, layout: &PivotLayout, column: usize) -> Value {
        let options = &self.definition.options;
        if !options.field_headers {
            return Value::Blank;
        }

        let first = layout
            .level_columns
            .iter()
            .position(|&level_column| usize::from(level_column) == column)
            .unwrap_or(0);

        match layout.row_levels[first] {
            Level::Field(depth)
                if options.row_levels[usize_from_u32(depth) - 1].form == Form::Compact =>
            {
                Value::text(options.row_caption.as_deref().unwrap_or(ROW_LABELS_CAPTION))
            }
            Level::Values
                if options.values_form == Form::Compact && !self.definition.rows.is_empty() =>
            {
                Value::text(options.row_caption.as_deref().unwrap_or(ROW_LABELS_CAPTION))
            }
            Level::Field(depth) => {
                self.field_caption(self.definition.rows[usize_from_u32(depth) - 1])
            }
            Level::Values => Value::text(VALUES_CAPTION),
        }
    }

    fn column_header_caption(&self, layout: &PivotLayout, offset: usize) -> Value {
        let options = &self.definition.options;
        if !options.field_headers {
            return Value::Blank;
        }

        let compact = options
            .column_levels
            .first()
            .is_none_or(|level| level.form == Form::Compact);
        if compact {
            return if offset == 0 {
                Value::text(
                    options
                        .column_caption
                        .as_deref()
                        .unwrap_or(COLUMN_LABELS_CAPTION),
                )
            } else {
                Value::Blank
            };
        }

        match layout
            .col_header_levels
            .get(offset)
            .map(|&level| layout.col_levels[usize::from(level)])
        {
            Some(Level::Field(depth)) => {
                self.field_caption(self.definition.columns[usize_from_u32(depth) - 1])
            }
            Some(Level::Values) => Value::text(VALUES_CAPTION),
            None => Value::Blank,
        }
    }

    fn column_label(&self, layout: &PivotLayout, line: Line, level: u16) -> Value {
        if line.level == ROOT_LEVEL {
            return if line.kind == LineKind::Total
                && Some(&level) == layout.col_header_levels.first()
            {
                self.grand_total_label(line, layout.values_shown_on_columns)
            } else {
                Value::Blank
            };
        }

        if level > line.level {
            return Value::Blank;
        }
        if level == line.level {
            return if line.kind == LineKind::Total {
                self.total_label(false, line, layout)
            } else {
                self.level_label(false, line, layout.col_levels[usize::from(level)])
            };
        }

        let repeats = match layout.col_levels[usize::from(level)] {
            Level::Field(depth) => {
                self.definition.options.column_levels[usize_from_u32(depth) - 1].repeats()
            }
            Level::Values => false,
        };
        if line.carry <= level || repeats {
            self.level_label(false, line, layout.col_levels[usize::from(level)])
        } else {
            Value::Blank
        }
    }

    fn body_cell(&self, layout: &PivotLayout, row: usize, column: usize) -> Value {
        let line = layout.row_lines[row];
        if column < layout.label_cols {
            return if layout.label_names_value() {
                Value::text(self.value_caption(0))
            } else {
                self.row_label(layout, line, column)
            };
        }

        let column_line = layout.col_lines[column - layout.label_cols];
        if !line.shows_values() || !column_line.shows_values() {
            return Value::Blank;
        }

        let named = if layout.values_on_rows {
            line.slot()
        } else {
            column_line.slot()
        };
        match named.or_else(|| self.single_value_slot()) {
            Some(slot) => {
                let groups = GroupPair {
                    row: line.group,
                    column: column_line.group,
                };
                self.value_cell(layout, groups, slot)
            }
            None => Value::Blank,
        }
    }

    /// No Σ Values level names a lone value field.
    pub(super) fn single_value_slot(&self) -> Option<usize> {
        (self.outputs.len() == 1).then_some(0)
    }

    /// Without the texts that the pivot shows for an empty cell or an error. Blank for a measure,
    /// whose values the cache doesn't have.
    pub(super) fn calculated_value(
        &self,
        layout: &PivotLayout,
        groups: GroupPair,
        slot: usize,
    ) -> Value {
        let output = self.outputs.get(slot);
        if output.is_none_or(|value| value.measure.is_some()) {
            return Value::Blank;
        }
        layout
            .shown_cell(slot, groups)
            .unwrap_or_else(|| self.slot_value(slot, groups))
    }

    /// An empty cell and an error show the captions of the pivot table options.
    fn value_cell(&self, layout: &PivotLayout, groups: GroupPair, slot: usize) -> Value {
        let output = self.outputs.get(slot);
        if output.is_none_or(|value| value.measure.is_some()) {
            return Value::Blank;
        }
        let options = &self.definition.options;
        match self.calculated_value(layout, groups, slot) {
            Value::Blank => options
                .empty_text
                .as_deref()
                .map_or(Value::Blank, Value::text),
            Value::Error(error) => options
                .error_text
                .as_deref()
                .map_or(Value::Error(error), Value::text),
            shown @ (Value::Number(_) | Value::Text(_) | Value::Bool(_)) => shown,
        }
    }

    /// A column to the left of the item's own shows the ancestor there when the line starts that
    /// ancestor's block (tabular form) or the ancestor repeats its labels.
    fn row_label(&self, layout: &PivotLayout, line: Line, column: usize) -> Value {
        match line.kind {
            LineKind::Blank => return Value::Blank,
            LineKind::Total if line.level == ROOT_LEVEL => {
                return if column == 0 {
                    self.grand_total_label(line, true)
                } else {
                    Value::Blank
                };
            }
            LineKind::Item | LineKind::Label | LineKind::Total => {}
        }
        let level = usize::from(line.level);
        let own = usize::from(layout.level_columns[level]);
        if column > own {
            return Value::Blank;
        }
        if column == own {
            return if line.kind == LineKind::Total {
                self.total_label(true, line, layout)
            } else {
                self.level_label(true, line, layout.row_levels[level])
            };
        }

        let ancestor = layout.column_levels[column];
        let repeats = match layout.row_levels[usize::from(ancestor)] {
            Level::Field(depth) => {
                self.definition.options.row_levels[usize_from_u32(depth) - 1].repeats()
            }
            Level::Values => false,
        };
        if line.carry <= ancestor || repeats {
            self.level_label(true, line, layout.row_levels[usize::from(ancestor)])
        } else {
            Value::Blank
        }
    }

    pub(super) fn level_label(&self, on_rows: bool, line: Line, level: Level) -> Value {
        match level {
            Level::Values => line
                .slot()
                .map_or(Value::Blank, |slot| Value::text(self.value_caption(slot))),
            Level::Field(depth) => {
                let axis = self.axis(on_rows);
                let group = axis.ancestor(line.group, depth);
                let fields = if on_rows {
                    &self.definition.rows
                } else {
                    &self.definition.columns
                };
                let key = &axis.groups[usize_from_u32(group)].label;
                let level = usize_from_u32(depth) - 1;
                self.item_caption(fields[level], key, || {
                    self.shown_label(on_rows, level, key.clone())
                })
            }
        }
    }

    /// An empty item shows "(blank)". `shown` is its key as its field shows it.
    fn item_caption(&self, field: usize, label: &Value, shown: impl FnOnce() -> Value) -> Value {
        if let Some(name) = self
            .definition
            .options
            .item_names
            .iter()
            .find(|name| name.field == field && same_item(&name.item, label))
        {
            return Value::text(name.name.as_str());
        }
        match label {
            Value::Blank => Value::text(BLANK_CAPTION),
            Value::Text(text) if text.is_empty() => Value::text(BLANK_CAPTION),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => shown(),
        }
    }

    /// Excel labels a subtotal `<item> Total`, or `<item> <value caption>` for one value of an item
    /// above Σ Values when its captions show.
    fn total_label(&self, on_rows: bool, line: Line, layout: &PivotLayout) -> Value {
        let (levels, values_shown) = if on_rows {
            (&layout.row_levels, true)
        } else {
            (&layout.col_levels, layout.values_shown_on_columns)
        };
        let label = self.level_label(on_rows, line, levels[usize::from(line.level)]);
        let item = caption_text(&label);
        let above_values = levels
            .iter()
            .position(|&level| level == Level::Values)
            .is_some_and(|values| values > usize::from(line.level));
        match line.slot() {
            Some(slot) if above_values && values_shown => {
                Value::text(format!("{item} {}", self.value_caption(slot)))
            }
            Some(_) | None => Value::text(format!("{item} {TOTAL_LABEL}")),
        }
    }

    /// With Σ Values' captions on the axis, one value shows `Total <value caption>`.
    fn grand_total_label(&self, line: Line, values_shown: bool) -> Value {
        match line.slot() {
            Some(slot) if values_shown => {
                Value::text(format!("{TOTAL_LABEL} {}", self.value_caption(slot)))
            }
            _ => Value::text(GRAND_TOTAL_LABEL),
        }
    }

    pub(super) fn custom_name(&self, field: usize) -> Option<&str> {
        let mut names = self.definition.options.field_names.iter();
        let (_, name) = names.find(|(named, _)| *named == field)?;
        Some(name)
    }

    /// A blank header gives `ColumnN`.
    pub(super) fn field_caption(&self, field: usize) -> Value {
        if let Some(name) = self.custom_name(field) {
            return Value::text(name);
        }
        match self.headers.get(field) {
            Some(Value::Blank) | None => Value::text(field_name(&Value::Blank, field)),
            Some(header) => header.clone(),
        }
    }
}

impl PivotCache {
    /// Gives the custom name (a measure's name), or "Sum of Field".
    fn value_caption(&self, slot: usize) -> String {
        let value = &self.outputs[slot];
        value.name.clone().unwrap_or_else(|| {
            format!(
                "{}{CAPTION_JOIN}{}",
                value.aggregation.caption(),
                field_name(&self.headers[value.field], value.field)
            )
        })
    }

    /// Case doesn't count. An ASCII caption "Sum of Field" is matched part by part instead of being
    /// built.
    pub(super) fn caption_is(&self, slot: usize, wanted: &str) -> bool {
        let value = &self.outputs[slot];
        if let Some(name) = &value.name {
            return same_name(name, wanted);
        }
        let aggregation = value.aggregation.caption();
        let field = field_name_ref(&self.headers[value.field], value.field);
        if !(wanted.is_ascii() && field.is_ascii()) {
            return same_name(&self.value_caption(slot), wanted);
        }
        let (start, rest) = wanted
            .split_at_checked(aggregation.len())
            .unwrap_or_default();
        let (of, end) = rest
            .split_at_checked(CAPTION_JOIN.len())
            .unwrap_or_default();
        start.eq_ignore_ascii_case(aggregation)
            && of.eq_ignore_ascii_case(CAPTION_JOIN)
            && end.eq_ignore_ascii_case(&field)
    }
}
