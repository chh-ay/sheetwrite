//! What a person sets for the layout of a pivot, for all of it and for each field.

use crate::eval::analysis::grouping::same_group_value;
use crate::types::Value;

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

    pub(super) const fn values(form: Form) -> Self {
        Self {
            form,
            subtotal: false,
            subtotal_top: false,
            repeat_labels: false,
            blank_after: false,
        }
    }

    pub(in crate::pivot) fn repeats(self) -> bool {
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
    pub(in crate::pivot) fn collapses(&self, label: &Value) -> bool {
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

pub(in crate::pivot) fn same_item(item: &Value, label: &Value) -> bool {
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
    /// These fields have a row each above the table, in this order. A slicer also filters by
    /// fields that have none.
    pub(crate) report_filters: Vec<usize>,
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
            report_filters: Vec::new(),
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
            + self.report_filters.capacity() * size_of::<usize>()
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
