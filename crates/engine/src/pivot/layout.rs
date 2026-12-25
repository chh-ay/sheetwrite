//! Excel's report layouts for a pivot's output; `cell_value.rs` says what each cell shows.
//! [`PivotCache::layout`] walks each axis tree once into a list of [`Line`]s: one per data row on
//! the row axis, one per value column on the column axis. A cell reads its row line and its column
//! line, so a value edit rewrites only the cells of the pairs it changed
//! ([`PivotCache::changed_offsets`]).

use rustc_hash::FxHashMap;

use super::{
    same_group_value, sort_indices_by, Axis, AxisOrder, Changes, PivotCache, PivotDefinition,
    PivotSource, ValueOrder, NO_GROUP, ROOT,
};
use crate::convert::{u16_from_usize, u32_from_usize, usize_from_u32};
use crate::types::{FormulaError, Value};

/// A larger output is `#NUM!`.
const MAX_PIVOT_OUTPUT_CELLS: usize = 1_000_000;

/// Excel sets this in Field Settings › Layout & Print.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Form {
    /// Each item has its own line; the next level's labels share its column, indented.
    #[default]
    Compact,
    /// Each item has its own line, and each level its own column.
    Outline,
    /// Each level has its own column; an item's label shares the line of its first child.
    Tabular,
}

/// `setPivots` sends one level's options in these bits.
const LEVEL_FORM_BITS: u32 = 0b11;
const LEVEL_OUTLINE: u32 = 1;
const LEVEL_TABULAR: u32 = 2;
const LEVEL_SUBTOTAL: u32 = 1 << 2;
const LEVEL_SUBTOTAL_TOP: u32 = 1 << 3;
const LEVEL_REPEAT_LABELS: u32 = 1 << 4;
const LEVEL_BLANK_AFTER: u32 = 1 << 5;
const LEVEL_KNOWN_BITS: u32 = (1 << 6) - 1;

/// Core resolves these from the whole-pivot Design commands and the field's own Field Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LevelOptions {
    pub(crate) form: Form,
    pub(crate) subtotal: bool,
    /// The subtotal is in the item's own line rather than after its children. Tabular form and Σ
    /// Values below the item put it after them anyway, as Excel does.
    pub(crate) subtotal_top: bool,
    /// The label shows on every line of the item's block (outline and tabular form).
    pub(crate) repeat_labels: bool,
    pub(crate) blank_after: bool,
}

impl LevelOptions {
    /// Returns `None` for an unknown bit or form.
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

    const fn values(form: Form) -> Self {
        Self {
            form,
            subtotal: false,
            subtotal_top: false,
            repeat_labels: false,
            blank_after: false,
        }
    }

    pub(super) fn repeats(self) -> bool {
        self.repeat_labels && self.form != Form::Compact
    }
}

/// Excel makes one by typing over an item label. The item compares as group keys do.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemName {
    pub(crate) field: usize,
    pub(crate) item: Value,
    pub(crate) name: String,
}

/// With `all`, every item but `items` is collapsed (Excel's Collapse Entire Field with exceptions).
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

/// An item moves by typing its name over another's label. The listed items come first, in this
/// order; the others keep their label order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ItemOrder {
    pub(crate) field: usize,
    pub(crate) items: Vec<Value>,
}

impl ItemOrder {
    /// An item that isn't listed ranks after every listed one.
    pub(crate) fn rank(&self, label: &Value) -> usize {
        self.items
            .iter()
            .position(|item| same_item(item, label))
            .unwrap_or(self.items.len())
    }
}

pub(super) fn same_item(item: &Value, label: &Value) -> bool {
    same_group_value(item, label)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OutputOptions {
    /// The levels are outermost first.
    pub(crate) row_levels: Vec<LevelOptions>,
    /// Columns always lay out in tabular form.
    pub(crate) column_levels: Vec<LevelOptions>,
    /// Σ Values is on the row axis rather than the column axis.
    pub(crate) values_on_rows: bool,
    /// This is Σ Values' position among its axis's fields; past the last is innermost.
    pub(crate) values_position: usize,
    pub(crate) values_form: Form,
    /// This shows the "Row Labels", "Column Labels" and field-name captions.
    pub(crate) field_headers: bool,
    /// Excel shows these rows for filters of fields off both axes; a dashboard's slicers filter
    /// without them.
    pub(crate) report_filter_rows: bool,
    /// The pivot table options call this "For empty cells show".
    pub(crate) empty_text: Option<String>,
    /// The pivot table options call this "For error values show".
    pub(crate) error_text: Option<String>,
    pub(crate) row_caption: Option<String>,
    pub(crate) column_caption: Option<String>,
    pub(crate) field_names: Vec<(usize, String)>,
    pub(crate) item_names: Vec<ItemName>,
    pub(crate) collapsed: Vec<Collapsed>,
    /// Only axis fields that have no sort have one.
    pub(crate) item_orders: Vec<ItemOrder>,
}

impl OutputOptions {
    /// A new `PivotTable` in Excel has `Form::Compact` and `true`. Subtotals are at the top in
    /// compact form.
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

/// A field is named by its depth on the axis, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Level {
    Field(u32),
    Values,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// This is an item's own line, with its values.
    Item,
    /// The item's values show in its total line, or nowhere when it has no subtotal.
    Label,
    /// This is a subtotal after an item's lines, or a grand total.
    Total,
    /// Excel can leave a line blank after an item.
    Blank,
}

/// Σ Values is on the other axis, or the pivot has none.
const NO_SLOT: u16 = u16::MAX;
/// The grand totals are the root's lines.
pub(super) const ROOT_LEVEL: u16 = u16::MAX;
const NO_CARRY: u16 = u16::MAX;
/// Excel's empty report reserves this box of cells, which core's overlay draws over.
const PLACEHOLDER_ROWS: usize = 18;
const PLACEHOLDER_COLS: usize = 3;
/// Report filter rows show a field caption and its selection.
const PAGE_COLS: usize = 2;

/// A line is a data row (row axis) or a value column (column axis).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) group: u32,
    /// This is [`NO_SLOT`] unless Σ Values is on the line's axis.
    slot: u16,
    /// This is the axis level of the line's item, or [`ROOT_LEVEL`].
    pub(super) level: u16,
    /// This is the shallowest level whose item starts on this line without a line of its own
    /// (tabular form): that item's label and its descendants' show here.
    pub(super) carry: u16,
    pub(crate) kind: LineKind,
}

impl Line {
    pub(super) fn slot(self) -> Option<usize> {
        (self.slot != NO_SLOT).then_some(usize::from(self.slot))
    }

    pub(super) const fn shows_values(self) -> bool {
        matches!(self.kind, LineKind::Item | LineKind::Total)
    }
}

fn axis_levels(fields: usize, values: u16, position: usize) -> Vec<Level> {
    let mut levels: Vec<Level> = (1..=u32_from_usize(fields)).map(Level::Field).collect();
    if values > 0 {
        levels.insert(position.min(fields), Level::Values);
    }
    levels
}

/// The children of a group are at `(start, end)` in the sorted child list.
type ChildSpans = FxHashMap<u32, (u32, u32)>;

/// The groups are in the order the layout lists them. Show Values As takes "previous" and "running"
/// from it too.
pub(super) struct Siblings {
    /// The root is left out. The children of group `g` are `groups[spans[g].0..spans[g].1]`.
    pub(super) groups: Vec<u32>,
    spans: ChildSpans,
}

impl Siblings {
    fn span(&self, parent: u32) -> (u32, u32) {
        self.spans.get(&parent).copied().unwrap_or_default()
    }
}

struct AxisWalk<'a> {
    axis: &'a Axis,
    levels: &'a [Level],
    options: &'a [LevelOptions],
    values_form: Form,
    /// This is 0 when Σ Values is on the other axis.
    values: u16,
    /// The index is the field's depth - 1.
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

    /// The axis's levels bound the recursion.
    fn walk(&mut self, group: u32, slot: u16, level: usize) {
        let options = self.level_options(level);
        let last = level + 1 == self.levels.len();
        // Excel's innermost field has neither subtotals nor blank lines, wherever Σ Values is.
        let field_below = self.levels[level + 1..]
            .iter()
            .any(|inner| matches!(inner, Level::Field(_)));

        let at = u16_from_usize(level);
        if last || self.collapses(group, level) {
            self.push(group, slot, at, LineKind::Item);
        } else {
            // A line holds one value per value column, so an item above Σ Values on its own axis
            // shows its subtotals after its lines.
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

    /// An item above Σ Values has one total line per value field.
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
    /// This leaves out groups without rows and those in `order.left_out`.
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

#[derive(Clone)]
pub(crate) struct PivotLayout {
    pub(crate) rows: usize,
    pub(crate) columns: usize,
    /// These are the report filter rows, then the column header rows.
    pub(crate) header_rows: usize,
    /// This counts the blank row below the report filters too, and is 0 without them.
    pub(crate) page_rows: usize,
    pub(crate) label_cols: usize,
    /// An empty report is Excel's box of blank cells below any report filter rows.
    pub(crate) placeholder: bool,
    pub(super) row_lines: Vec<Line>,
    pub(super) col_lines: Vec<Line>,
    pub(super) row_levels: Vec<Level>,
    pub(super) col_levels: Vec<Level>,
    pub(super) level_columns: Vec<u16>,
    /// This is the deepest row level of each label column.
    pub(super) column_levels: Vec<u16>,
    /// Only these column levels have a header row.
    pub(super) col_header_levels: Vec<u16>,
    pub(super) values_shown_on_columns: bool,
    pub(super) values_on_rows: bool,
    row_slots: usize,
    col_slots: usize,
    /// The line that shows the values of `(group, slot)` is at `group * slots + slot`, `NO_GROUP`
    /// when none does, so a changed pair finds its cells without a scan. Group ids are dense.
    row_positions: Vec<u32>,
    col_positions: Vec<u32>,
    pub(super) pages: Vec<usize>,
    /// Each output slot has its Show Values As results at `shown_rows[row group] * shown_width +
    /// shown_cols[column group]`; a slot that shows its aggregates has none.
    shown: Vec<Vec<Value>>,
    shown_rows: Vec<u32>,
    shown_cols: Vec<u32>,
    shown_width: usize,
}

impl PivotLayout {
    /// The report filter rows aren't counted: `columns` is larger when they are wider, as above a
    /// single value.
    pub(crate) const fn report_columns(&self) -> usize {
        self.label_cols + self.col_lines.len()
    }

    /// Excel lays out a pivot with column fields and no row field so.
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

    /// The axis without Σ Values is looked up once.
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

    /// Returns `None` when the layout hides the pair. A group added after the layout was built is
    /// hidden too.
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

    /// Returns `None` for a slot that shows its aggregate.
    pub(super) fn shown_cell(&self, slot: usize, groups: (u32, u32)) -> Option<Value> {
        let cells = self.shown.get(slot).filter(|cells| !cells.is_empty())?;
        let row = *self.shown_rows.get(usize_from_u32(groups.0))?;
        let column = *self.shown_cols.get(usize_from_u32(groups.1))?;
        let index = usize_from_u32(row) * self.shown_width + usize_from_u32(column);
        Some(cells.get(index).cloned().unwrap_or(Value::Blank))
    }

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

/// Returns `None` for a hidden group.
fn shown(positions: &[u32], group: u32, slots: usize, slot: usize) -> Option<usize> {
    positions
        .get(usize_from_u32(group) * slots + slot)
        .filter(|&&position| position != NO_GROUP)
        .map(|&position| usize_from_u32(position))
}

/// These are each group's index among the shown groups (`NO_GROUP` for others), by group id, and
/// the shown groups in line order.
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

/// These are the filters on fields off both axes, in page order, as indices into the definition's
/// filters. A dashboard's pivot shows none.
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

pub(super) const fn page_words(pages: usize) -> usize {
    pages.div_ceil(usize_from_u32(u64::BITS))
}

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

type LabelColumns = (Vec<u16>, Vec<u16>);

/// The report filter rows take two columns. Fails with `#NUM!` past [`MAX_PIVOT_OUTPUT_CELLS`].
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

/// A level follows a compact level in its column (core indents it there) and starts a new column
/// otherwise.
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
    header_rows: usize,
    page_rows: usize,
    placeholder: bool,
}

/// Each of the `pages` report filters takes one row, with a blank row after them. `column_headers`
/// is `None` without column fields. With no column at all, the output is Excel's empty-report box.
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
        header_rows,
        page_rows,
        placeholder,
    })
}

/// Every value field has one when Σ Values is on columns, and so has the one value field of a pivot
/// without label columns, whose caption heads its only column.
const fn column_value_slots(values_on_rows: bool, values: u16, label_cols: usize) -> u16 {
    if !values_on_rows && (values > 1 || (values == 1 && label_cols == 0)) {
        values
    } else {
        0
    }
}

impl PivotCache {
    /// Fails with `#NUM!` past [`MAX_PIVOT_OUTPUT_CELLS`].
    pub(crate) fn layout(&self) -> Result<PivotLayout, FormulaError> {
        self.layout_leaving_out(&[], &[])
    }

    /// `rows` and `columns` flag groups by id: a model pivot's items whose every measure is BLANK,
    /// which Excel's pivot table does not list. Empty flags leave out nothing. The flags are not
    /// kept, so a pivot costs no memory for them.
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
        // Excel's Σ Values field exists with two or more value fields. One value field heads its
        // column from the corner, or through a caption row when no label column holds the corner.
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
        let mut col_lines = self.walk_axis(false, &col_levels, col_values, &col_siblings);
        if !has_columns && values == 0 {
            col_lines.clear();
        }
        let values_shown_on_columns = col_values > 0;
        let col_header_levels: Vec<u16> = (0..u16_from_usize(col_levels.len())).collect();
        let pages = self.pages.clone();
        let shape = output_shape(
            pages.len(),
            label_cols,
            col_lines.len(),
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

    /// This counts the grand total too: group ids are below it.
    pub(crate) const fn axis_groups(&self, on_rows: bool) -> usize {
        self.axis(on_rows).groups.len()
    }

    /// A leaf group is this deep.
    pub(crate) const fn axis_width(&self, on_rows: bool) -> usize {
        self.axis(on_rows).width
    }

    /// The grand total is its own parent.
    pub(crate) fn group_parent(&self, on_rows: bool, group: u32) -> u32 {
        self.axis(on_rows).groups[usize_from_u32(group)].parent
    }

    /// The levels in `sort` are ordered by value, and the groups flagged in `left_out` are left
    /// out.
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

    /// `row` is counted below the header rows. The grand total has depth 0, a group of the `n`th
    /// row field `n`. A compact layout shows every row field's labels in one column, so this names
    /// the field a label belongs to. Returns `None` past the last row.
    pub(crate) fn row_depth(&self, layout: &PivotLayout, row: usize) -> Option<u32> {
        let line = layout.row_lines.get(row)?;
        self.row_axis
            .groups
            .get(usize_from_u32(line.group))
            .map(|entry| entry.depth)
    }

    /// A filter that no row fails has the caption "(All)".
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

    /// Returns ascending row-major offsets, or `None` when the output needs a new layout. Report
    /// filter captions are always among them: they follow both the filter and the rows it leaves
    /// out.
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
        // Show Values As reads other pairs, and a sort by value may reorder the items.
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
