//! What one cell of a pivot's output is, for core's in-grid commands (the
//! pivot menu, a double-click, Generate `GETPIVOTDATA`, typing over a
//! label and the +/- buttons): its part of the report, the value field it
//! shows or names, the row and column groups behind it, and the field whose
//! label or caption it is. Show Details lists the source rows behind a value
//! from the same groups.
//!
//! It reads the layout's lines ([`super::layout`]) rather than the output
//! cells, so every report layout (compact, outline or tabular form per
//! field, subtotals at the top or the bottom, blank lines, Σ Values on
//! either axis, hidden field headers, report filter rows) answers alike.

use std::ops::Range;

use super::layout::{Level, Line, LineKind, PivotLayout, ROOT_LEVEL};
use super::{PivotCache, NO_GROUP};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::Value;

/// Receives one +/- button: its level, its field's depth and whether the item is collapsed.
type PushButton<'a> = dyn FnMut(u16, u32, bool) + 'a;

/// One expand button as [`PivotCache::expand_buttons`] lists it: the
/// cell's row and column, whether the item is collapsed, and its depth.
fn button((row, column): (usize, usize), collapsed: bool, depth: u32) -> [u32; 4] {
    [
        u32_from_usize(row),
        u32_from_usize(column),
        u32::from(collapsed),
        depth,
    ]
}

/// The part of a pivot's report a cell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CellArea {
    /// Outside the output, or the empty report's box.
    Outside = 0,
    /// A report filter row: its field's caption or its selection.
    Page = 1,
    /// "Row Labels", or a row field's caption in outline or tabular form.
    RowHeader = 2,
    /// "Column Labels", or a column field's caption.
    ColumnHeader = 3,
    /// A value field's caption.
    ValueHeader = 4,
    /// A row item's label, a subtotal's label or "Grand Total".
    RowLabel = 5,
    /// A column item's label, a subtotal's label or "Grand Total".
    ColumnLabel = 6,
    /// An aggregate, a subtotal or a grand total.
    Value = 7,
    Blank = 8,
}

/// What one output cell is. Groups are the axis groups of its line, whose
/// ancestors are its items; a group at the root is a grand total.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellPath {
    pub(crate) area: CellArea,
    /// The value field the cell shows or names, an index into the outputs.
    pub(crate) slot: Option<usize>,
    /// The row group of the cell's line; `None` off the body.
    pub(crate) row_group: Option<u32>,
    /// The column group of the cell's line; `None` over the label columns.
    pub(crate) col_group: Option<u32>,
    /// The axis (`true` for rows) and depth (from 1) of the field whose
    /// label or caption the cell shows: a label names its own item or an
    /// ancestor's, an outline or tabular caption its field. `None` for a
    /// compact "Row Labels" or "Column Labels" and for a grand total.
    pub(crate) field: Option<(bool, u32)>,
    /// A report filter row's field, a source field index.
    pub(crate) page_field: Option<usize>,
}

impl CellPath {
    const fn area(area: CellArea) -> Self {
        Self {
            area,
            slot: None,
            row_group: None,
            col_group: None,
            field: None,
            page_field: None,
        }
    }
}

/// One data row or value column of the output, as [`PivotCache::axis_lines`] lists it.
pub(crate) struct AxisLine<'a> {
    pub(crate) kind: LineKind,
    /// Its value field when Σ Values is on the axis.
    pub(crate) slot: Option<usize>,
    /// Its items, as [`PivotCache::group_items`] gives them.
    pub(crate) items: Vec<(usize, &'a Value)>,
}

impl PivotCache {
    /// What output cell (`row`, `column`) of `layout` is; see [`CellPath`].
    pub(crate) fn cell_path(&self, layout: &PivotLayout, row: usize, column: usize) -> CellPath {
        if row >= layout.rows || column >= layout.columns {
            return CellPath::area(CellArea::Outside);
        }
        if row < layout.page_rows {
            return self.page_path(layout, row, column);
        }
        if column >= layout.report_columns() {
            return CellPath::area(CellArea::Outside);
        }
        if row < layout.header_rows {
            return self.header_path(layout, row - layout.page_rows, column);
        }
        let Some(&line) = layout.row_lines.get(row - layout.header_rows) else {
            return CellPath::area(CellArea::Outside);
        };
        if column < layout.label_cols {
            return self.row_label_path(layout, line, column);
        }
        let Some(&column_line) = layout.col_lines.get(column - layout.label_cols) else {
            return CellPath::area(CellArea::Outside);
        };
        let mut path = CellPath::area(CellArea::Blank);
        path.row_group = Some(line.group);
        path.col_group = Some(column_line.group);
        if line.shows_values() && column_line.shows_values() {
            path.area = CellArea::Value;
            path.slot = if layout.values_on_rows {
                line.slot()
            } else {
                column_line.slot()
            }
            .or_else(|| (self.outputs.len() == 1).then_some(0));
        }
        path
    }

    /// A report filter row: its caption and selection name its field.
    fn page_path(&self, layout: &PivotLayout, row: usize, column: usize) -> CellPath {
        let field = layout
            .pages
            .get(row)
            .and_then(|&index| self.definition.filters.get(index))
            .map(|filter| filter.field);
        match field {
            Some(page_field) if column < 2 => CellPath {
                page_field: Some(page_field),
                ..CellPath::area(CellArea::Page)
            },
            Some(_) | None => CellPath::area(CellArea::Blank),
        }
    }

    /// A header cell: the corner's value caption, the row captions in the
    /// last header row, the column captions in the first, and the column
    /// labels and value captions between (`header_cell` in `cell_value.rs`).
    fn header_path(&self, layout: &PivotLayout, row: usize, column: usize) -> CellPath {
        let has_columns = !self.definition.columns.is_empty();
        let headers = self.definition.options.field_headers;
        let body_header_rows = layout.header_rows - layout.page_rows;
        if column < layout.label_cols {
            if layout.label_names_value() {
                return CellPath::area(CellArea::Blank);
            }

            if row == 0
                && column == 0
                && has_columns
                && !layout.values_shown_on_columns
                && self.outputs.len() == 1
            {
                return CellPath {
                    slot: Some(0),
                    ..CellPath::area(CellArea::ValueHeader)
                };
            }
            if row + 1 != body_header_rows || !headers {
                return CellPath::area(CellArea::Blank);
            }
            return CellPath {
                field: self.row_caption_field(layout, column),
                ..CellPath::area(CellArea::RowHeader)
            };
        }

        let Some(&line) = layout.col_lines.get(column - layout.label_cols) else {
            return CellPath::area(CellArea::Outside);
        };
        if !has_columns {
            let slot = line
                .slot()
                .or_else(|| (self.outputs.len() == 1).then_some(0));
            return match slot {
                Some(value_slot) if !layout.values_on_rows => CellPath {
                    slot: Some(value_slot),
                    col_group: Some(line.group),
                    ..CellPath::area(CellArea::ValueHeader)
                },
                Some(_) | None => CellPath::area(CellArea::Blank),
            };
        }
        if row == 0 {
            return self.column_caption_path(layout, column - layout.label_cols);
        }
        let level = layout.col_header_levels.get(row - 1).copied();
        self.column_label_path(layout, line, level)
    }

    /// The field of the caption over label column `column`: none for a compact
    /// "Row Labels", the column's first field otherwise.
    fn row_caption_field(&self, layout: &PivotLayout, column: usize) -> Option<(bool, u32)> {
        let first = layout
            .level_columns
            .iter()
            .position(|&level_column| usize::from(level_column) == column)?;
        match layout.row_levels.get(first)? {
            Level::Field(depth)
                if self
                    .definition
                    .options
                    .row_levels
                    .get(usize_from_u32(*depth) - 1)
                    .is_some_and(|level| level.form != super::layout::Form::Compact) =>
            {
                Some((true, *depth))
            }
            Level::Field(_) | Level::Values => None,
        }
    }

    /// The caption row above the value columns: "Column Labels" in compact
    /// form over the first value column, else each column level's caption.
    fn column_caption_path(&self, layout: &PivotLayout, offset: usize) -> CellPath {
        let options = &self.definition.options;
        if !options.field_headers {
            return CellPath::area(CellArea::Blank);
        }
        let compact = options
            .column_levels
            .first()
            .is_none_or(|level| level.form == super::layout::Form::Compact);
        if compact {
            return if offset == 0 {
                CellPath::area(CellArea::ColumnHeader)
            } else {
                CellPath::area(CellArea::Blank)
            };
        }
        match layout
            .col_header_levels
            .get(offset)
            .and_then(|&level| layout.col_levels.get(usize::from(level)))
        {
            Some(Level::Field(depth)) => CellPath {
                field: Some((false, *depth)),
                ..CellPath::area(CellArea::ColumnHeader)
            },
            Some(Level::Values) => CellPath::area(CellArea::ColumnHeader),
            None => CellPath::area(CellArea::Blank),
        }
    }

    /// The label of column `line` in the header row of column level
    /// `shown` (`column_label` in layout.rs).
    fn column_label_path(&self, layout: &PivotLayout, line: Line, shown: Option<u16>) -> CellPath {
        let mut path = CellPath::area(CellArea::Blank);
        path.col_group = Some(line.group);
        let Some(level) = shown else {
            return path;
        };
        if line.level == ROOT_LEVEL {
            if line.kind == LineKind::Total && Some(&level) == layout.col_header_levels.first() {
                path.area = CellArea::ColumnLabel;
                path.slot = line.slot();
            }
            return path;
        }
        let shows = level == line.level
            || (level < line.level
                && (line.carry <= level || self.column_level_repeats(layout, level)));
        if !shows {
            return path;
        }
        match layout.col_levels.get(usize::from(level)) {
            Some(Level::Field(depth)) if self.axis(false).item_at(line.group, *depth).is_none() => {
            }
            Some(Level::Field(depth)) => {
                path.area = CellArea::ColumnLabel;
                path.field = Some((false, *depth));
            }
            Some(Level::Values) => {
                path.area = CellArea::ValueHeader;
                path.slot = line.slot();
            }
            None => {}
        }
        path
    }

    fn column_level_repeats(&self, layout: &PivotLayout, level: u16) -> bool {
        match layout.col_levels.get(usize::from(level)) {
            Some(Level::Field(depth)) => self
                .definition
                .options
                .column_levels
                .get(usize_from_u32(*depth) - 1)
                .is_some_and(|options| options.repeats()),
            Some(Level::Values) | None => false,
        }
    }

    fn row_level_repeats(&self, layout: &PivotLayout, level: u16) -> bool {
        match layout.row_levels.get(usize::from(level)) {
            Some(Level::Field(depth)) => self
                .definition
                .options
                .row_levels
                .get(usize_from_u32(*depth) - 1)
                .is_some_and(|options| options.repeats()),
            Some(Level::Values) | None => false,
        }
    }

    /// Label column `column` of row `line` (`row_label` in layout.rs): its
    /// item's label in its level's column, an ancestor's to its left where
    /// the line shows it.
    fn row_label_path(&self, layout: &PivotLayout, line: Line, column: usize) -> CellPath {
        let mut path = CellPath::area(CellArea::Blank);
        path.row_group = Some(line.group);
        if layout.label_names_value() {
            path.area = CellArea::ValueHeader;
            path.slot = Some(0);
            return path;
        }

        match line.kind {
            LineKind::Blank => return path,
            LineKind::Total if line.level == ROOT_LEVEL => {
                if column == 0 {
                    path.area = CellArea::RowLabel;
                    path.slot = line.slot();
                }
                return path;
            }
            LineKind::Item | LineKind::Label | LineKind::Total => {}
        }
        let Some(&own) = layout.level_columns.get(usize::from(line.level)) else {
            return path;
        };
        let level = if column == usize::from(own) {
            line.level
        } else if column < usize::from(own) {
            let Some(&ancestor) = layout.column_levels.get(column) else {
                return path;
            };
            if line.carry > ancestor && !self.row_level_repeats(layout, ancestor) {
                return path;
            }
            ancestor
        } else {
            return path;
        };
        match layout.row_levels.get(usize::from(level)) {
            Some(Level::Field(depth)) if self.axis(true).item_at(line.group, *depth).is_none() => {}
            Some(Level::Field(depth)) => {
                path.area = CellArea::RowLabel;
                path.field = Some((true, *depth));
                path.slot = line.slot();
            }
            Some(Level::Values) => {
                path.area = CellArea::ValueHeader;
                path.slot = line.slot();
            }
            None => {}
        }
        path
    }

    /// The data rows (`on_rows`) or value columns of `layout`, in output
    /// order. None for an empty report.
    pub(crate) fn axis_lines<'a>(
        &'a self,
        layout: &'a PivotLayout,
        on_rows: bool,
    ) -> impl Iterator<Item = AxisLine<'a>> {
        let lines: &[Line] = if layout.placeholder {
            &[]
        } else if on_rows {
            &layout.row_lines
        } else {
            &layout.col_lines
        };

        lines.iter().map(move |line| AxisLine {
            kind: line.kind,
            slot: line.slot(),
            items: self.group_items(on_rows, line.group),
        })
    }

    /// The items of `group` on the row axis (`on_rows`) or the column axis:
    /// each ancestor's field, as the definition names it, and key, outermost
    /// first. Empty for a grand total.
    pub(crate) fn group_items(&self, on_rows: bool, group: u32) -> Vec<(usize, &Value)> {
        let axis = self.axis(on_rows);
        let fields = if on_rows {
            &self.definition.rows
        } else {
            &self.definition.columns
        };
        let Some(entry) = axis.groups.get(usize_from_u32(group)) else {
            return Vec::new();
        };
        (1..=entry.depth)
            .filter_map(|depth| {
                let field = *fields.get(usize_from_u32(depth) - 1)?;
                let ancestor = axis.ancestor(group, depth);
                Some((field, &axis.groups.get(usize_from_u32(ancestor))?.label))
            })
            .collect()
    }

    /// The source rows behind the values of `groups`, a row group and a
    /// column group, ascending: the rows the pivot counts (its filters keep
    /// them) whose leaf groups descend from both. A collapsed item's rows
    /// stay under it, as its totals count them.
    pub(crate) fn detail_rows(&self, groups: (u32, u32)) -> Vec<u32> {
        let depth = |on_rows: bool, group: u32| {
            self.axis(on_rows)
                .groups
                .get(usize_from_u32(group))
                .map(|entry| entry.depth)
        };
        let (Some(row_depth), Some(col_depth)) = (depth(true, groups.0), depth(false, groups.1))
        else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for (row, (&row_leaf, &col_leaf)) in self.row_leaf.iter().zip(&self.col_leaf).enumerate() {
            if row_leaf == NO_GROUP || col_leaf == NO_GROUP {
                continue;
            }
            if self.row_axis.ancestor(row_leaf, row_depth) == groups.0
                && self.col_axis.ancestor(col_leaf, col_depth) == groups.1
            {
                rows.push(u32_from_usize(row));
            }
        }
        rows
    }

    /// Excel's +/- buttons in output rows `rows`: `[row, col, collapsed,
    /// depth]`, the depth (from 1) of the item's field on its axis,
    /// for each output cell that shows the label of an item of a field that
    /// is not the innermost of its axis, with `collapsed` 1 when its inner
    /// items are hidden. Totals and blank lines have none. It walks only the
    /// lines of `rows`, so a window of a long pivot costs its own rows.
    pub(crate) fn expand_buttons(&self, layout: &PivotLayout, rows: Range<usize>) -> Vec<u32> {
        let mut buttons = Vec::new();
        if layout.placeholder {
            return buttons;
        }
        let body = layout.header_rows;
        let lines = rows.start.saturating_sub(body)..rows.end.saturating_sub(body);
        let row_lines = layout.row_lines.get(lines.clone()).unwrap_or_default();
        for (offset, &line) in row_lines.iter().enumerate() {
            let row = body + lines.start + offset;
            self.push_line_buttons(layout, true, line, &mut |level, depth, collapsed| {
                let level_column = layout.level_columns.get(usize::from(level));
                let found = level_column.map(|&column| (row, usize::from(column)));
                buttons.extend(
                    found
                        .into_iter()
                        .flat_map(|at| button(at, collapsed, depth)),
                );
            });
        }
        let header_rows = layout.page_rows + 1..layout.header_rows;
        if rows.start >= header_rows.end || rows.end <= header_rows.start {
            return buttons;
        }
        for (index, &line) in layout.col_lines.iter().enumerate() {
            let column = layout.label_cols + index;
            self.push_line_buttons(layout, false, line, &mut |level, depth, collapsed| {
                let header = layout
                    .col_header_levels
                    .iter()
                    .position(|&shown| shown == level);
                let header_row = header.map(|index| layout.page_rows + 1 + index);
                let found = header_row
                    .filter(|row| rows.contains(row))
                    .map(|row| (row, column));
                buttons.extend(
                    found
                        .into_iter()
                        .flat_map(|at| button(at, collapsed, depth)),
                );
            });
        }
        buttons
    }

    /// Calls `push(level, depth, collapsed)` for each level whose item label `line`
    /// shows and whose field has inner fields: its own level, and in tabular
    /// form the outer levels whose items start on it.
    fn push_line_buttons(
        &self,
        layout: &PivotLayout,
        on_rows: bool,
        line: Line,
        push: &mut PushButton<'_>,
    ) {
        if line.level == ROOT_LEVEL || !matches!(line.kind, LineKind::Item | LineKind::Label) {
            return;
        }
        let (levels, fields) = if on_rows {
            (&layout.row_levels, &self.definition.rows)
        } else {
            (&layout.col_levels, &self.definition.columns)
        };
        let axis = self.axis(on_rows);
        for level in line.carry.min(line.level)..=line.level {
            let Some(Level::Field(depth)) = levels.get(usize::from(level)) else {
                continue;
            };
            if usize_from_u32(*depth) >= fields.len() {
                continue;
            }
            let Some(&field) = fields.get(usize_from_u32(*depth) - 1) else {
                continue;
            };
            let Some(group) = axis.item_at(line.group, *depth) else {
                continue;
            };
            let Some(entry) = axis.groups.get(usize_from_u32(group)) else {
                continue;
            };
            let collapsed = self
                .definition
                .options
                .collapsed
                .iter()
                .find(|collapsed| collapsed.field == field)
                .is_some_and(|collapsed| collapsed.collapses(&entry.label));
            push(level, *depth, collapsed);
        }
    }
}
