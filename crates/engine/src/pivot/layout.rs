//! Excel's report layouts for a pivot's output: compact, outline and tabular
//! form per field, subtotals at the top or the bottom of their item or none,
//! repeated item labels, a blank line after each item, collapsed items,
//! Σ Values on either axis, the report filter rows above the report, and
//! pivot table options' captions for empty cells and errors.
//!
//! [`PivotCache::layout`] walks each axis tree once into a list of
//! [`Line`]s: one per data row on the row axis, one per value column on the
//! column axis. A cell reads its row line and its column line, so a value
//! edit rewrites only the cells of the pairs it changed
//! ([`PivotCache::changed_offsets`]).

use rustc_hash::FxHashMap;

use super::{
    caption_text, compare_group_values, field_name, key_part, sort_indices_by, Axis, AxisOrder,
    Changes, PivotCache, PivotDefinition, PivotSource, ValueOrder, BLANK_CAPTION,
    COLUMN_LABELS_CAPTION, GRAND_TOTAL_LABEL, MAX_PIVOT_OUTPUT_CELLS, NO_GROUP, ROOT,
    ROW_LABELS_CAPTION,
};
use crate::convert::{u16_from_usize, u32_from_usize, usize_from_u32};
use crate::eval::analysis::grouping::TOTAL_LABEL;
use crate::types::{FormulaError, Value};

/// How an axis level shows its items (Excel's Field Settings › Layout &
/// Print).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Form {
    /// An own line per item; the next level's labels share its column,
    /// indented.
    #[default]
    Compact,
    /// An own line and an own column per item.
    Outline,
    /// An own column; an item's label shares the line of its first child.
    Tabular,
}

/// Bits of one level's options on the wire (see `setPivots`).
const LEVEL_FORM_BITS: u32 = 0b11;
const LEVEL_OUTLINE: u32 = 1;
const LEVEL_TABULAR: u32 = 2;
const LEVEL_SUBTOTAL: u32 = 1 << 2;
const LEVEL_SUBTOTAL_TOP: u32 = 1 << 3;
const LEVEL_REPEAT_LABELS: u32 = 1 << 4;
const LEVEL_BLANK_AFTER: u32 = 1 << 5;
const LEVEL_KNOWN_BITS: u32 = (1 << 6) - 1;

/// Excel's layout settings of one axis field, resolved by core from the
/// whole-pivot Design commands and the field's own Field Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LevelOptions {
    pub(crate) form: Form,
    /// Show the item's subtotal (Subtotals › Automatic).
    pub(crate) subtotal: bool,
    /// In the item's own line rather than after its children; tabular form
    /// and Σ Values below the item put it after them anyway, as Excel does.
    pub(crate) subtotal_top: bool,
    /// Repeat the item's label on every line of its block (outline and
    /// tabular form).
    pub(crate) repeat_labels: bool,
    pub(crate) blank_after: bool,
}

impl LevelOptions {
    /// A level's options from their wire bits; `None` for an unknown bit or
    /// form.
    pub(crate) const fn from_bits(bits: u32) -> Option<Self> {
        if bits & !LEVEL_KNOWN_BITS != 0 {
            return None;
        }
        let form = match bits & LEVEL_FORM_BITS {
            0 => Form::Compact,
            LEVEL_OUTLINE => Form::Outline,
            LEVEL_TABULAR => Form::Tabular,
            _ => return None,
        };
        Some(Self {
            form,
            subtotal: bits & LEVEL_SUBTOTAL != 0,
            subtotal_top: bits & LEVEL_SUBTOTAL_TOP != 0,
            repeat_labels: bits & LEVEL_REPEAT_LABELS != 0,
            blank_after: bits & LEVEL_BLANK_AFTER != 0,
        })
    }

    /// The options of the Σ Values level: its form, and nothing else.
    const fn values(form: Form) -> Self {
        Self {
            form,
            subtotal: false,
            subtotal_top: false,
            repeat_labels: false,
            blank_after: false,
        }
    }

    /// Whether the item's label also shows on the other lines of its block.
    pub(super) fn repeats(self) -> bool {
        self.repeat_labels && self.form != Form::Compact
    }
}

/// A custom caption for one item of a field (Excel's typing over an item
/// label). The item compares as group keys do.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemName {
    pub(crate) field: usize,
    pub(crate) item: Value,
    pub(crate) name: String,
}

/// The collapsed items of one axis field: `items`, or with `all` every item
/// but `items` (Excel's Collapse Entire Field with exceptions).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Collapsed {
    pub(crate) field: usize,
    pub(crate) all: bool,
    pub(crate) items: Vec<Value>,
}

impl Collapsed {
    pub(super) fn collapses(&self, label: &Value) -> bool {
        self.all != self.items.iter().any(|item| same_item(item, label))
    }
}

/// Excel's manual item order of one axis field (an item moved by typing its
/// name over another's label): the listed items in this order, ahead of
/// the items the list leaves out, which keep their label order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemOrder {
    pub(crate) field: usize,
    pub(crate) items: Vec<Value>,
}

impl ItemOrder {
    /// The place of the item labelled `label`: its position in the list,
    /// or after every listed item.
    pub(crate) fn rank(&self, label: &Value) -> usize {
        self.items
            .iter()
            .position(|item| same_item(item, label))
            .unwrap_or(self.items.len())
    }
}

/// Whether `item`, a definition's value, names the group labelled `label`.
fn same_item(item: &Value, label: &Value) -> bool {
    key_part(item).is_ok() && compare_group_values(item, label).is_eq()
}

/// What a pivot's output shows besides its fields and values.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OutputOptions {
    /// One per row field, outermost first.
    pub(crate) row_levels: Vec<LevelOptions>,
    /// One per column field; columns always lay out in tabular form.
    pub(crate) column_levels: Vec<LevelOptions>,
    /// Σ Values on the row axis rather than the column axis.
    pub(crate) values_on_rows: bool,
    /// Σ Values' position among its axis's fields; past the last is innermost.
    pub(crate) values_position: usize,
    /// The form of Σ Values on the row axis.
    pub(crate) values_form: Form,
    /// The "Row Labels", "Column Labels" and field-name captions.
    pub(crate) field_headers: bool,
    /// Excel's report filter rows for filters of fields off both axes; a
    /// dashboard's slicers filter without them.
    pub(crate) report_filter_rows: bool,
    /// The pivot table options' "For empty cells show".
    pub(crate) empty_text: Option<String>,
    /// The pivot table options' "For error values show".
    pub(crate) error_text: Option<String>,
    /// Custom "Row Labels" and "Column Labels" captions.
    pub(crate) row_caption: Option<String>,
    pub(crate) column_caption: Option<String>,
    /// Custom field captions: `(field, name)`.
    pub(crate) field_names: Vec<(usize, String)>,
    pub(crate) item_names: Vec<ItemName>,
    pub(crate) collapsed: Vec<Collapsed>,
    /// Manual item orders of axis fields that have no sort.
    pub(crate) item_orders: Vec<ItemOrder>,
}

impl OutputOptions {
    /// Excel's compact or tabular `form` for `rows` and `columns` fields,
    /// with or without subtotals, at the top in compact form: the defaults
    /// of a new `PivotTable` with `Form::Compact` and `true`.
    pub(crate) fn uniform(rows: usize, columns: usize, form: Form, subtotals: bool) -> Self {
        let level = LevelOptions {
            form,
            subtotal: subtotals,
            subtotal_top: form == Form::Compact,
            repeat_labels: false,
            blank_after: false,
        };
        Self {
            row_levels: vec![level; rows],
            column_levels: vec![level; columns],
            values_on_rows: false,
            values_position: usize::MAX,
            values_form: level.form,
            field_headers: true,
            report_filter_rows: true,
            empty_text: None,
            error_text: None,
            row_caption: None,
            column_caption: None,
            field_names: Vec::new(),
            item_names: Vec::new(),
            collapsed: Vec::new(),
            item_orders: Vec::new(),
        }
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        let text = |text: &Option<String>| text.as_ref().map_or(0, String::capacity);
        (self.row_levels.capacity() + self.column_levels.capacity()) * size_of::<LevelOptions>()
            + [
                &self.empty_text,
                &self.error_text,
                &self.row_caption,
                &self.column_caption,
            ]
            .into_iter()
            .map(text)
            .sum::<usize>()
            + self.field_names.capacity() * size_of::<(usize, String)>()
            + self
                .field_names
                .iter()
                .map(|(_, name)| name.capacity())
                .sum::<usize>()
            + self.item_names.capacity() * size_of::<ItemName>()
            + self
                .item_names
                .iter()
                .map(|name| name.name.capacity())
                .sum::<usize>()
            + self.collapsed.capacity() * size_of::<Collapsed>()
            + self
                .collapsed
                .iter()
                .map(|collapsed| collapsed.items.capacity() * size_of::<Value>())
                .sum::<usize>()
            + self.item_orders.capacity() * size_of::<ItemOrder>()
            + self
                .item_orders
                .iter()
                .map(|order| order.items.capacity() * size_of::<Value>())
                .sum::<usize>()
    }
}

/// One level of an axis: a field, by its depth on the axis (from 1), or
/// Σ Values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    Field(u32),
    Values,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// An item's own line, with its values.
    Item,
    /// An item's own line without values: they show in its total line, or
    /// nowhere when the item has no subtotal.
    Label,
    /// A subtotal after an item's lines, or a grand total.
    Total,
    /// Excel's blank line after an item.
    Blank,
}

/// No value slot: Σ Values is on the other axis, or the pivot has none.
const NO_SLOT: u16 = u16::MAX;
/// The level of the root's lines, the grand totals.
pub(super) const ROOT_LEVEL: u16 = u16::MAX;
/// No item label carried onto a line.
const NO_CARRY: u16 = u16::MAX;
/// Excel's empty report reserves this box of cells, which core's overlay
/// draws over.
const PLACEHOLDER_ROWS: usize = 18;
const PLACEHOLDER_COLS: usize = 3;
/// Report filter rows show a field caption and its selection.
const PAGE_COLS: usize = 2;
/// The caption of a report filter that hides no item.
const ALL_ITEMS_CAPTION: &str = "(All)";
/// The caption of a report filter that keeps several items.
const MULTIPLE_ITEMS_CAPTION: &str = "(Multiple Items)";
const VALUES_CAPTION: &str = "Values";

/// One data row (row axis) or value column (column axis) of the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) group: u32,
    /// The value field of the line when Σ Values is on its axis.
    slot: u16,
    /// The axis level of the line's item, or [`ROOT_LEVEL`].
    pub(super) level: u16,
    /// The shallowest level whose item starts on this line without a line
    /// of its own (tabular form): that item's label and its descendants'
    /// show here.
    pub(super) carry: u16,
    pub(crate) kind: LineKind,
}

impl Line {
    /// The line's value field when Σ Values is on its axis.
    pub(super) fn slot(self) -> Option<usize> {
        (self.slot != NO_SLOT).then_some(usize::from(self.slot))
    }

    /// Whether the line shows values: an item's own line or a total.
    pub(super) const fn shows_values(self) -> bool {
        matches!(self.kind, LineKind::Item | LineKind::Total)
    }
}

/// The levels of an axis with `fields` fields and Σ Values at `position`
/// when it holds `values` value fields.
fn axis_levels(fields: usize, values: u16, position: usize) -> Vec<Level> {
    let mut levels: Vec<Level> = (1..=u32_from_usize(fields)).map(Level::Field).collect();
    if values > 0 {
        levels.insert(position.min(fields), Level::Values);
    }
    levels
}

/// The children of each group: `(start, end)` in the sorted child list.
type ChildSpans = FxHashMap<u32, (u32, u32)>;

/// The groups of an axis in the order its layout lists them. Show Values As
/// takes "previous" and "running" from it too.
pub(super) struct Siblings {
    /// Every group but the root. The children of group `g` are
    /// `groups[spans[g].0..spans[g].1]`.
    pub(super) groups: Vec<u32>,
    spans: ChildSpans,
}

impl Siblings {
    fn span(&self, parent: u32) -> (u32, u32) {
        self.spans.get(&parent).copied().unwrap_or_default()
    }
}

/// The walk of one axis tree into its [`Line`]s.
struct AxisWalk<'a> {
    axis: &'a Axis,
    levels: &'a [Level],
    options: &'a [LevelOptions],
    values_form: Form,
    /// Value fields on this axis; 0 when Σ Values is on the other one.
    values: u16,
    /// The collapsed items of each field level, by depth - 1.
    collapsed: Vec<Option<&'a Collapsed>>,
    siblings: &'a Siblings,
    lines: Vec<Line>,
    carry: u16,
}

impl AxisWalk<'_> {
    const fn level_options(&self, level: usize) -> LevelOptions {
        match self.levels[level] {
            Level::Field(depth) => self.options[usize_from_u32(depth) - 1],
            Level::Values => LevelOptions::values(self.values_form),
        }
    }

    fn values_level(&self) -> Option<usize> {
        self.levels.iter().position(|&level| level == Level::Values)
    }

    fn collapses(&self, group: u32, level: usize) -> bool {
        let Level::Field(depth) = self.levels[level] else {
            return false;
        };
        self.collapsed[usize_from_u32(depth) - 1].is_some_and(|collapsed| {
            collapsed.collapses(&self.axis.groups[usize_from_u32(group)].label)
        })
    }

    /// The lines of every item, then the grand totals with `totals`.
    fn walk_root(mut self, totals: bool) -> Vec<Line> {
        if self.levels.is_empty() {
            return vec![Line {
                group: ROOT,
                slot: NO_SLOT,
                level: ROOT_LEVEL,
                carry: NO_CARRY,
                kind: LineKind::Item,
            }];
        }
        self.walk_children(ROOT, NO_SLOT, 0);
        let has_fields = self
            .levels
            .iter()
            .any(|level| matches!(level, Level::Field(_)));
        if totals && has_fields {
            self.push_totals(ROOT, NO_SLOT, ROOT_LEVEL, self.values > 0);
        }
        self.lines
    }

    /// The items at `level` under `group`, in order.
    fn walk_children(&mut self, group: u32, slot: u16, level: usize) {
        match self.levels[level] {
            Level::Values => {
                for value in 0..self.values {
                    self.walk(group, value, level);
                }
            }
            Level::Field(_) => {
                let (start, end) = self.siblings.span(group);
                for index in start..end {
                    let child = self.siblings.groups[usize_from_u32(index)];
                    self.walk(child, slot, level);
                }
            }
        }
    }

    /// The lines of one item at `level` and of its descendants. Recursion
    /// is bounded by the axis's levels.
    fn walk(&mut self, group: u32, slot: u16, level: usize) {
        let options = self.level_options(level);
        let last = level + 1 == self.levels.len();
        // Subtotals and blank lines belong to items with inner fields:
        // Excel's innermost field has neither, wherever Σ Values is.
        let field_below = self.levels[level + 1..]
            .iter()
            .any(|inner| matches!(inner, Level::Field(_)));
        let at = u16_from_usize(level);
        if last || self.collapses(group, level) {
            self.push(group, slot, at, LineKind::Item);
        } else {
            // A line holds one value per value column, so an item above
            // Σ Values on its own axis shows its subtotals after its lines.
            let above_values = self.values_level().is_some_and(|values| values > level);
            let subtotal = options.subtotal && field_below;
            let own_line = options.form != Form::Tabular;
            let total_on_top = subtotal && options.subtotal_top && own_line && !above_values;
            let kind = if total_on_top {
                LineKind::Item
            } else {
                LineKind::Label
            };
            if own_line {
                self.push(group, slot, at, kind);
            } else {
                self.carry = self.carry.min(at);
            }
            self.walk_children(group, slot, level + 1);
            if subtotal && !total_on_top {
                self.push_totals(group, slot, at, above_values);
            }
        }
        if options.blank_after && field_below {
            self.push(group, slot, at, LineKind::Blank);
        }
    }

    /// One total line, or one per value field for an item above Σ Values.
    fn push_totals(&mut self, group: u32, slot: u16, level: u16, above_values: bool) {
        if above_values {
            for value in 0..self.values {
                self.push(group, value, level, LineKind::Total);
            }
        } else {
            self.push(group, slot, level, LineKind::Total);
        }
    }

    fn push(&mut self, group: u32, slot: u16, level: u16, kind: LineKind) {
        let carry = if kind == LineKind::Blank {
            NO_CARRY
        } else {
            std::mem::replace(&mut self.carry, NO_CARRY)
        };
        self.lines.push(Line {
            group,
            slot,
            level,
            carry,
            kind,
        });
    }
}

impl Axis {
    /// Leaves out groups without rows and those in `order.left_out`.
    fn siblings(&self, order: &AxisOrder<'_>) -> Siblings {
        let mut groups: Vec<u32> = (1..u32_from_usize(self.groups.len()))
            .filter(|&group| self.groups[usize_from_u32(group)].rows > 0)
            .filter(|&group| {
                !order
                    .left_out
                    .get(usize_from_u32(group))
                    .copied()
                    .unwrap_or(false)
            })
            .collect();
        sort_indices_by(&mut groups, &mut |left, right| {
            let (left_group, right_group) = (
                &self.groups[usize_from_u32(left)],
                &self.groups[usize_from_u32(right)],
            );
            left_group
                .parent
                .cmp(&right_group.parent)
                .then_with(|| order.compare(left, right, left_group, right_group))
        });

        // Siblings are adjacent after the sort.
        let mut spans = ChildSpans::default();
        for (position, &group) in groups.iter().enumerate() {
            let parent = self.groups[usize_from_u32(group)].parent;
            let start = u32_from_usize(position);
            spans
                .entry(parent)
                .and_modify(|span| span.1 = start + 1)
                .or_insert((start, start + 1));
        }
        Siblings { groups, spans }
    }
}

/// The output shape of a pivot and what each data row and value column shows.
pub(crate) struct PivotLayout {
    pub(crate) rows: usize,
    pub(crate) columns: usize,
    /// Rows above the first data row: the report filter rows, then the
    /// column header rows.
    pub(crate) header_rows: usize,
    /// The report filter rows and the blank row below them; 0 without.
    pub(crate) page_rows: usize,
    pub(crate) label_cols: usize,
    /// The columns of the report below the report filter rows. `columns` is
    /// larger when those rows are wider, as above a single value.
    pub(crate) report_columns: usize,
    /// The empty report: Excel's box of blank cells below any report
    /// filter rows.
    pub(crate) placeholder: bool,
    /// One line per data row, top to bottom.
    pub(super) row_lines: Vec<Line>,
    /// One line per value column, left to right.
    pub(super) col_lines: Vec<Line>,
    /// The levels of each axis, outermost first.
    pub(super) row_levels: Vec<Level>,
    pub(super) col_levels: Vec<Level>,
    /// The label column of each row level.
    pub(super) level_columns: Vec<u16>,
    /// The deepest row level of each label column.
    pub(super) column_levels: Vec<u16>,
    /// The column levels that have a header row, in order.
    pub(super) col_header_levels: Vec<u16>,
    /// Whether Σ Values' captions show as a level on the column axis.
    pub(super) values_shown_on_columns: bool,
    pub(super) values_on_rows: bool,
    /// Value slots that index the positions of each axis.
    row_slots: usize,
    col_slots: usize,
    /// The line that shows the values of `(group, slot)` at index
    /// `group * slots + slot`, `NO_GROUP` when none does, so a changed pair
    /// finds its cells without a scan. Group ids are dense.
    row_positions: Vec<u32>,
    col_positions: Vec<u32>,
    /// The report filters, as indices into the definition's filters.
    pub(super) pages: Vec<usize>,
    /// Each output slot's cells as its Show Values As calculation shows
    /// them, `shown_rows[row group] * shown_width + shown_cols[column group]`;
    /// empty for a slot that shows its aggregates as they are.
    shown: Vec<Vec<Value>>,
    shown_rows: Vec<u32>,
    shown_cols: Vec<u32>,
    shown_width: usize,
}

impl PivotLayout {
    /// Whether the one label column names the one value field: Excel's
    /// layout of a pivot with column fields and no row field.
    pub(super) const fn label_names_value(&self) -> bool {
        self.row_levels.is_empty() && self.label_cols > 0
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        (self.row_lines.capacity() + self.col_lines.capacity()) * size_of::<Line>()
            + (self.row_levels.capacity() + self.col_levels.capacity()) * size_of::<Level>()
            + (self.level_columns.capacity()
                + self.column_levels.capacity()
                + self.col_header_levels.capacity())
                * size_of::<u16>()
            + (self.row_positions.capacity() + self.col_positions.capacity()) * size_of::<u32>()
            + self.pages.capacity() * size_of::<usize>()
            + (self.shown_rows.capacity() + self.shown_cols.capacity()) * size_of::<u32>()
            + self
                .shown
                .iter()
                .map(|cells| cells.capacity() * size_of::<Value>())
                .sum::<usize>()
    }

    /// Pushes the output offsets of the `values` value cells of `groups`
    /// that the layout shows: the axis without Σ Values is looked up once.
    fn push_pair_offsets(&self, groups: (u32, u32), values: usize, offsets: &mut Vec<usize>) {
        let at = |row: usize, column: usize| {
            (self.header_rows + row) * self.columns + self.label_cols + column
        };
        if self.values_on_rows {
            let Some(column) = shown(&self.col_positions, groups.1, self.col_slots, 0) else {
                return;
            };
            let rows = (0..values.min(self.row_slots))
                .filter_map(|slot| shown(&self.row_positions, groups.0, self.row_slots, slot));
            offsets.extend(rows.map(|row| at(row, column)));
        } else {
            let Some(row) = shown(&self.row_positions, groups.0, self.row_slots, 0) else {
                return;
            };
            let columns = (0..values.min(self.col_slots))
                .filter_map(|slot| shown(&self.col_positions, groups.1, self.col_slots, slot));
            offsets.extend(columns.map(|column| at(row, column)));
        }
    }

    /// The output offset of value `slot` of the pair of `row_group` and
    /// `col_group`, unless the layout hides it. A group added after the
    /// layout was built is hidden too.
    pub(crate) fn value_offset(
        &self,
        row_group: u32,
        col_group: u32,
        slot: usize,
    ) -> Option<usize> {
        let (row_slot, col_slot) = if self.values_on_rows {
            (slot, 0)
        } else {
            (0, slot)
        };
        let row = shown(&self.row_positions, row_group, self.row_slots, row_slot)?;
        let column = shown(&self.col_positions, col_group, self.col_slots, col_slot)?;
        Some((self.header_rows + row) * self.columns + self.label_cols + column)
    }

    /// Value field `slot` of `groups` as its Show Values As calculation
    /// shows it; `None` for a slot that shows its aggregate.
    fn shown_cell(&self, slot: usize, groups: (u32, u32)) -> Option<Value> {
        let cells = self.shown.get(slot).filter(|cells| !cells.is_empty())?;
        let row = *self.shown_rows.get(usize_from_u32(groups.0))?;
        let column = *self.shown_cols.get(usize_from_u32(groups.1))?;
        let index = usize_from_u32(row) * self.shown_width + usize_from_u32(column);
        Some(cells.get(index).cloned().unwrap_or(Value::Blank))
    }

    /// Whether some line shows values of `group` of the row axis (`on_rows`)
    /// or the column axis.
    pub(crate) fn shows_group(&self, on_rows: bool, group: u32) -> bool {
        let (positions, slots) = if on_rows {
            (&self.row_positions, self.row_slots)
        } else {
            (&self.col_positions, self.col_slots)
        };
        let start = usize_from_u32(group) * slots;
        positions
            .get(start..start + slots)
            .is_some_and(|lines| lines.iter().any(|&line| line != NO_GROUP))
    }
}

/// The position at `group * slots + slot`, unless hidden.
fn shown(positions: &[u32], group: u32, slots: usize, slot: usize) -> Option<usize> {
    positions
        .get(usize_from_u32(group) * slots + slot)
        .filter(|&&position| position != NO_GROUP)
        .map(|&position| usize_from_u32(position))
}

/// The groups of `lines` that show values, once each in line order, and
/// each group's index among them (`NO_GROUP` for others), by group id.
/// Each shown group's index among them by group id, and the shown groups
/// in line order.
type ShownGroups = (Vec<u32>, Vec<u32>);

fn shown_groups(lines: &[Line], groups: usize) -> ShownGroups {
    let mut index = vec![NO_GROUP; groups];
    let mut shown = Vec::new();
    for line in lines.iter().filter(|line| line.shows_values()) {
        if let Some(entry) = index
            .get_mut(usize_from_u32(line.group))
            .filter(|entry| **entry == NO_GROUP)
        {
            *entry = u32_from_usize(shown.len());
            shown.push(line.group);
        }
    }
    (index, shown)
}

/// The report filters of `definition`: its filters on fields off both
/// axes, as indices into its filters, in page order; none when the pivot
/// shows no report filter rows (a dashboard's).
pub(super) fn report_filters(definition: &PivotDefinition) -> Vec<usize> {
    if !definition.options.report_filter_rows {
        return Vec::new();
    }
    (0..definition.filters.len())
        .filter(|&index| {
            let field = definition.filters[index].field;
            !definition.rows.contains(&field) && !definition.columns.contains(&field)
        })
        .collect()
}

/// Words of report filter bits per source row.
pub(super) const fn page_words(pages: usize) -> usize {
    pages.div_ceil(usize_from_u32(u64::BITS))
}

/// The line that shows each `(group, slot)`'s values; see
/// [`PivotLayout::row_positions`].
fn line_positions(lines: &[Line], groups: usize, slots: usize) -> Vec<u32> {
    let mut positions = vec![NO_GROUP; groups * slots];
    for (position, line) in lines.iter().enumerate() {
        if !line.shows_values() {
            continue;
        }
        let index = usize_from_u32(line.group) * slots + line.slot().unwrap_or(0);
        if let Some(entry) = positions.get_mut(index) {
            *entry = u32_from_usize(position);
        }
    }
    positions
}

type OutputSize = (usize, usize);

/// The label column of each row level, and the deepest level of each
/// label column.
type LabelColumns = (Vec<u16>, Vec<u16>);

/// The output's rows and columns: the report filter rows, which take two
/// columns, above the body. Fails with `#NUM!` past
/// [`MAX_PIVOT_OUTPUT_CELLS`].
fn output_size(
    page_rows: usize,
    body_rows: usize,
    body_cols: usize,
) -> Result<OutputSize, FormulaError> {
    let rows = page_rows + body_rows;
    let columns = if page_rows == 0 {
        body_cols
    } else {
        body_cols.max(PAGE_COLS)
    };
    match rows.checked_mul(columns) {
        Some(cells) if cells <= MAX_PIVOT_OUTPUT_CELLS => Ok((rows, columns)),
        Some(_) | None => Err(FormulaError::Num),
    }
}

/// The label column of each row level, and the deepest level of each label
/// column: a level follows a compact level in its column (core indents it
/// there) and starts a new column otherwise.
fn label_columns(levels: &[Level], options: &OutputOptions) -> LabelColumns {
    let form = |level: Level| match level {
        Level::Field(depth) => options.row_levels[usize_from_u32(depth) - 1].form,
        Level::Values => options.values_form,
    };
    let mut columns = Vec::with_capacity(levels.len());
    let mut column = 0u16;
    for index in 0..levels.len() {
        if index > 0 && form(levels[index - 1]) != Form::Compact {
            column += 1;
        }
        columns.push(column);
    }
    let mut deepest = vec![0u16; columns.last().map_or(0, |&last| usize::from(last) + 1)];
    for (level, &column) in columns.iter().enumerate() {
        deepest[usize::from(column)] = u16_from_usize(level);
    }
    (columns, deepest)
}

/// Where the parts of a pivot's output go: its size, the rows above the
/// body, the report filter rows among them, and whether it is Excel's empty
/// report box.
struct OutputShape {
    rows: usize,
    columns: usize,
    report_columns: usize,
    header_rows: usize,
    page_rows: usize,
    placeholder: bool,
}

/// The shape of an output with `pages` report filters (one row each and a
/// blank row), `label_cols` and `value_cols` columns, `column_headers`
/// column label rows (`None` without column fields) and `body_lines` data
/// rows. With no column at all, the output is Excel's empty-report box.
/// Fails with `#NUM!` past [`MAX_PIVOT_OUTPUT_CELLS`].
fn output_shape(
    pages: usize,
    label_cols: usize,
    value_cols: usize,
    column_headers: Option<usize>,
    body_lines: usize,
) -> Result<OutputShape, FormulaError> {
    let page_rows = if pages == 0 { 0 } else { pages + 1 };
    let placeholder = label_cols + value_cols == 0;
    let body_header_rows = 1 + column_headers.unwrap_or(0);
    let (body_rows, body_cols, header_rows) = if placeholder {
        (PLACEHOLDER_ROWS, PLACEHOLDER_COLS, page_rows)
    } else {
        (
            body_header_rows + body_lines,
            label_cols + value_cols,
            page_rows + body_header_rows,
        )
    };
    let (rows, columns) = output_size(page_rows, body_rows, body_cols)?;
    Ok(OutputShape {
        rows,
        columns,
        report_columns: body_cols,
        header_rows,
        page_rows,
        placeholder,
    })
}

/// The value slots on the column axis: every value field when the Σ Values
/// field is on columns, and the one value field of a pivot without label
/// columns, whose caption heads its only column.
const fn column_value_slots(values_on_rows: bool, values: u16, label_cols: usize) -> u16 {
    if !values_on_rows && (values > 1 || (values == 1 && label_cols == 0)) {
        values
    } else {
        0
    }
}

impl PivotCache {
    /// The output shape and order. Fails with `#NUM!` past
    /// [`MAX_PIVOT_OUTPUT_CELLS`].
    pub(crate) fn layout(&self) -> Result<PivotLayout, FormulaError> {
        self.layout_leaving_out(&[], &[])
    }

    /// [`Self::layout`] without the groups flagged in `rows` and `columns`,
    /// indexed by group id: a model pivot's items whose every measure is
    /// BLANK, which Excel's pivot table does not list. Empty flags leave out
    /// nothing. The flags are not kept, so a pivot costs no memory for them.
    pub(crate) fn layout_leaving_out(
        &self,
        rows: &[bool],
        columns: &[bool],
    ) -> Result<PivotLayout, FormulaError> {
        let definition = &self.definition;
        let options = &definition.options;
        let Ok(values) = u16::try_from(self.outputs.len()) else {
            return Err(FormulaError::Num);
        };
        // Excel's Σ Values field exists with two or more value fields. One
        // value field heads its column from the corner, or through a caption
        // row when no label column holds the corner.
        let values_on_rows = options.values_on_rows && values > 1;
        let row_values = if values_on_rows { values } else { 0 };
        let row_levels = axis_levels(definition.rows.len(), row_values, options.values_position);
        let (row_sort, col_sort) = (self.value_order(true), self.value_order(false));
        let row_siblings = (self.row_axis).siblings(&self.axis_order(true, &row_sort, rows));
        let col_siblings = (self.col_axis).siblings(&self.axis_order(false, &col_sort, columns));
        let has_rows = !definition.rows.is_empty();
        let has_columns = !definition.columns.is_empty();
        let mut row_lines = self.walk_axis(true, &row_levels, row_values, &row_siblings);
        if !has_rows && values == 0 {
            // Excel shows the column labels alone, without a data row.
            row_lines.clear();
        }

        let (level_columns, column_levels) = label_columns(&row_levels, options);
        let names_value = !has_rows && has_columns && values == 1;
        let label_cols = column_levels.len() + usize::from(names_value);

        let col_values = column_value_slots(values_on_rows, values, label_cols);
        let col_levels = axis_levels(
            definition.columns.len(),
            col_values,
            options.values_position,
        );
        let col_lines = self.walk_axis(false, &col_levels, col_values, &col_siblings);
        let values_shown_on_columns = col_values > 0;
        let col_header_levels: Vec<u16> = (0..u16_from_usize(col_levels.len())).collect();
        let shows_value_columns = has_columns || values > 0;
        let value_cols = if shows_value_columns {
            col_lines.len()
        } else {
            0
        };
        let pages = self.pages.clone();
        let shape = output_shape(
            pages.len(),
            label_cols,
            value_cols,
            has_columns.then_some(col_header_levels.len()),
            row_lines.len(),
        )?;

        let row_slots = usize::from(row_values.max(1));
        let col_slots = usize::from(col_values.max(1));
        let (shown_rows, row_groups) = shown_groups(&row_lines, self.row_axis.groups.len());
        let (shown_cols, col_groups) = shown_groups(&col_lines, self.col_axis.groups.len());
        let shown = self.shown_values(&row_groups, &col_groups, [&row_siblings, &col_siblings]);
        let row_positions = line_positions(&row_lines, self.row_axis.groups.len(), row_slots);
        let col_positions = line_positions(&col_lines, self.col_axis.groups.len(), col_slots);
        Ok(PivotLayout {
            rows: shape.rows,
            columns: shape.columns,
            header_rows: shape.header_rows,
            page_rows: shape.page_rows,
            label_cols,
            report_columns: shape.report_columns,
            placeholder: shape.placeholder,
            row_lines,
            col_lines,
            row_levels,
            col_levels,
            level_columns,
            column_levels,
            col_header_levels,
            values_shown_on_columns,
            values_on_rows,
            row_slots,
            col_slots,
            row_positions,
            col_positions,
            pages,
            shown,
            shown_rows,
            shown_cols,
            shown_width: col_groups.len(),
        })
    }

    /// The number of groups on the row axis (`on_rows`) or the column axis,
    /// the grand total included: group ids are below it.
    pub(crate) const fn axis_groups(&self, on_rows: bool) -> usize {
        self.axis(on_rows).groups.len()
    }

    /// The number of fields on the row axis (`on_rows`) or the column axis:
    /// a leaf group is this deep.
    pub(crate) const fn axis_width(&self, on_rows: bool) -> usize {
        self.axis(on_rows).width
    }

    /// The parent of a group on the row axis (`on_rows`) or the column axis;
    /// the grand total is its own parent.
    pub(crate) fn group_parent(&self, on_rows: bool, group: u32) -> u32 {
        self.axis(on_rows).groups[usize_from_u32(group)].parent
    }

    /// The item order of the row axis (`on_rows`) or the column axis, with
    /// `sort`, its levels sorted by value, leaving out the groups flagged in
    /// `left_out`.
    fn axis_order<'a>(
        &'a self,
        on_rows: bool,
        sort: &'a ValueOrder,
        left_out: &'a [bool],
    ) -> AxisOrder<'a> {
        let definition = &self.definition;
        AxisOrder {
            descending: if on_rows {
                &definition.row_descending
            } else {
                &definition.column_descending
            },
            fields: if on_rows {
                &definition.rows
            } else {
                &definition.columns
            },
            manual: &definition.options.item_orders,
            sort,
            left_out,
        }
    }

    /// The lines of the row axis (`on_rows`) or the column axis.
    fn walk_axis(
        &self,
        on_rows: bool,
        levels: &[Level],
        values: u16,
        siblings: &Siblings,
    ) -> Vec<Line> {
        let definition = &self.definition;
        let options = &definition.options;
        let (axis, fields, totals) = if on_rows {
            (&self.row_axis, &definition.rows, definition.row_totals)
        } else {
            (
                &self.col_axis,
                &definition.columns,
                definition.column_totals,
            )
        };
        // Columns lay out in tabular form, subtotals after their items.
        let column_options: Vec<LevelOptions>;
        let level_options = if on_rows {
            &options.row_levels
        } else {
            column_options = options
                .column_levels
                .iter()
                .map(|&level| LevelOptions {
                    form: Form::Tabular,
                    subtotal_top: false,
                    blank_after: false,
                    ..level
                })
                .collect();
            &column_options
        };
        let collapsed = fields
            .iter()
            .map(|&field| {
                options
                    .collapsed
                    .iter()
                    .find(|collapsed| collapsed.field == field)
            })
            .collect();
        AxisWalk {
            axis,
            levels,
            options: level_options,
            values_form: if on_rows {
                options.values_form
            } else {
                Form::Tabular
            },
            values,
            collapsed,
            siblings,
            lines: Vec::new(),
            carry: NO_CARRY,
        }
        .walk_root(totals)
    }

    /// The axis depth of output data row `row` of `layout`, counted below the
    /// header rows: 0 for the grand total, `n` for a group of the `n`th row
    /// field. A compact layout shows every row field's labels in one column,
    /// so this names the field a label belongs to. `None` past the last row.
    pub(crate) fn row_depth(&self, layout: &PivotLayout, row: usize) -> Option<u32> {
        let line = layout.row_lines.get(row)?;
        self.row_axis
            .groups
            .get(usize_from_u32(line.group))
            .map(|entry| entry.depth)
    }

    /// The value of the output cell at row-major `offset` of `layout`.
    pub(crate) fn cell(&self, layout: &PivotLayout, offset: usize) -> Value {
        #[cfg(test)]
        self.output_reads.set(self.output_reads.get() + 1);

        let (row, column) = (offset.div_euclid(layout.columns), offset % layout.columns);
        if row < layout.page_rows {
            self.page_cell(layout, row, column)
        } else if layout.placeholder || column >= layout.report_columns {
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

    /// Records which report filters source `row` fails, which decides
    /// whether a filter's caption is "(All)".
    pub(super) fn track_pages(&mut self, row: usize, source: &impl PivotSource) {
        let words = page_words(self.pages.len());
        for (page, &index) in self.pages.iter().enumerate() {
            let filter = &self.definition.filters[index];
            let fails = !filter.keeps(&source.value(row, filter.field), &mut self.folded);
            let word = row * words + page.div_euclid(usize_from_u32(u64::BITS));
            let bit = 1u64 << (page % usize_from_u32(u64::BITS));
            let Some(bits) = self.page_bits.get_mut(word) else {
                continue;
            };
            if fails == (*bits & bit != 0) {
                continue;
            }
            *bits ^= bit;
            if fails {
                self.page_misses[page] += 1;
            } else {
                self.page_misses[page] -= 1;
            }
        }
    }

    /// The cells of the installed `layout` whose values may differ after
    /// `changes`, as ascending row-major offsets; `None` when the output
    /// needs a new layout. Report filter captions are always among them: they
    /// follow both the filter and the rows it leaves out.
    pub(crate) fn changed_offsets(
        &self,
        layout: &PivotLayout,
        changes: &Changes,
    ) -> Option<Vec<usize>> {
        let Changes::Cells { pairs, .. } = changes else {
            return None;
        };
        if layout.placeholder {
            return None;
        }
        // Show Values As reads other pairs, and a sort by value may reorder
        // the items.
        let reads_other_pairs = !self.definition.value_sorts.is_empty()
            || self.outputs.iter().any(|value| value.show_as.is_some());
        if reads_other_pairs && !pairs.is_empty() {
            return None;
        }

        let values = self.outputs.len();
        let mut offsets = Vec::with_capacity(layout.pages.len() + pairs.len() * values);
        offsets.extend((0..layout.pages.len()).map(|page| page * layout.columns + 1));
        for &pair in pairs {
            layout.push_pair_offsets(pair, values, &mut offsets);
        }
        offsets.sort_unstable();
        offsets.dedup();
        Some(offsets)
    }
}
