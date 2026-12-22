//! What each cell of a pivot's output shows: report filter rows, headers,
//! labels and values, in Excel's captions. `cell_path.rs` says what each
//! cell is, and `layout.rs` where it goes.

use super::layout::{same_item, Form, Level, Line, LineKind, PivotLayout, ROOT_LEVEL};
use super::{
    caption_text, field_name, PivotCache, BLANK_CAPTION, COLUMN_LABELS_CAPTION, GRAND_TOTAL_LABEL,
    ROW_LABELS_CAPTION,
};
use crate::convert::usize_from_u32;
use crate::eval::analysis::grouping::TOTAL_LABEL;
use crate::types::Value;

/// The caption of a report filter that hides no item.
const ALL_ITEMS_CAPTION: &str = "(All)";
/// The caption of a report filter that keeps several items.
const MULTIPLE_ITEMS_CAPTION: &str = "(Multiple Items)";
const VALUES_CAPTION: &str = "Values";

impl PivotCache {
    /// The value of the output cell at row-major `offset` of `layout`.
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

    /// A report filter row: the field's caption, then "(All)", its one kept
    /// item, or "(Multiple Items)". The row after the last is blank.
    pub(super) fn page_cell(&self, layout: &PivotLayout, row: usize, column: usize) -> Value {
        let Some(&index) = layout.pages.get(row) else {
            return Value::Blank;
        };
        let filter = &self.definition.filters[index];
        match column {
            0 => self.field_caption(filter.field),
            1 if self.page_misses.get(row).copied().unwrap_or(0) == 0 => {
                Value::text(ALL_ITEMS_CAPTION)
            }
            1 => match filter.keep.as_slice() {
                [item] => self.item_caption(filter.field, item, || {
                    super::item_label(&self.groups, self.source_width, filter.field, item.clone())
                }),
                _ => Value::text(MULTIPLE_ITEMS_CAPTION),
            },
            _ => Value::Blank,
        }
    }

    /// A header cell, as Excel lays out a pivot's header. With column
    /// fields, the first row holds the one value field's caption in the
    /// corner and "Column Labels" (compact) or each column level's caption
    /// above the value columns; the column labels follow, one row per
    /// column level. The last header row holds "Row Labels" (compact) or
    /// each label column's field caption above the label columns.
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

    /// The caption above label column `column`: "Row Labels" over a compact
    /// column, else its field's caption.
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

    /// The caption row above the value columns: "Column Labels" in compact
    /// form, else one column level's caption per value column.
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

    /// The label of column line `line` in the header row of column level
    /// `level`.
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

    /// A data row cell: the row labels, then one value per value column.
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
            Some(slot) => self.value_cell(layout, (line.group, column_line.group), slot),
            None => Value::Blank,
        }
    }

    /// The slot of a lone value field, which no Σ Values level names.
    fn single_value_slot(&self) -> Option<usize> {
        (self.outputs.len() == 1).then_some(0)
    }

    /// Value field `slot` of a pair of groups, as its Show Values As
    /// calculation shows it, with the pivot table options' captions for an
    /// empty cell and an error.
    fn value_cell(&self, layout: &PivotLayout, groups: (u32, u32), slot: usize) -> Value {
        if self
            .outputs
            .get(slot)
            .is_none_or(|value| value.measure.is_some())
        {
            return Value::Blank;
        }
        let options = &self.definition.options;
        match layout
            .shown_cell(slot, groups)
            .unwrap_or_else(|| self.slot_value(slot, groups))
        {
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

    /// Label column `column` of row line `line`: the item's own label in its
    /// level's column; in a column to its left, the label of the ancestor
    /// there when the line starts that ancestor's block (tabular form) or
    /// the ancestor repeats its labels.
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

    /// The label of `line`'s item or ancestor at `level`: a value field's
    /// caption, or an item's caption.
    fn level_label(&self, on_rows: bool, line: Line, level: Level) -> Value {
        match level {
            Level::Values => line
                .slot()
                .map_or(Value::Blank, |slot| Value::text(self.value_caption(slot))),
            Level::Field(depth) => {
                let axis = self.axis(on_rows);
                let Some(group) = axis.item_at(line.group, depth) else {
                    return Value::Blank;
                };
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

    /// An item's caption in the output: its custom name, "(blank)" for an
    /// empty item, else `shown`, its key as its field shows it (a grouped
    /// field's item text).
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

    /// "<item> Total", or "<item> <value caption>" for one value of an item
    /// above Σ Values when its captions show, as Excel labels subtotals on
    /// the row (`on_rows`) or column axis of `layout`.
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

    /// "Grand Total", or "Total <value caption>" for one value when Σ Values'
    /// captions show on the axis.
    fn grand_total_label(&self, line: Line, values_shown: bool) -> Value {
        match line.slot() {
            Some(slot) if values_shown => {
                Value::text(format!("{TOTAL_LABEL} {}", self.value_caption(slot)))
            }
            _ => Value::text(GRAND_TOTAL_LABEL),
        }
    }

    /// A field's caption: its custom name, its header, or `ColumnN` when
    /// blank.
    pub(super) fn field_caption(&self, field: usize) -> Value {
        if let Some((_, name)) = self
            .definition
            .options
            .field_names
            .iter()
            .find(|(named, _)| *named == field)
        {
            return Value::text(name.as_str());
        }
        match self.headers.get(field) {
            Some(Value::Blank) | None => Value::text(field_name(&Value::Blank, field)),
            Some(header) => header.clone(),
        }
    }
}
