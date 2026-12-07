//! Incremental cache of one pivot table (the full engine's pivot feature; the
//! `PIVOTBY` formula does not use it).
//!
//! For each source row the cache keeps the group it belongs to on the row
//! axis and on the column axis, and the values it contributed. For every pair
//! of row and column groups, at every level (leaf, subtotal and grand total),
//! it keeps one partial aggregate per value field. An edit of k source rows
//! removes the old contribution of each row and adds the new one in every
//! pair of groups on the row's paths: O(k · (row levels + 1) · (column
//! levels + 1) · value fields) partial updates, independent of the source
//! size.
//!
//! COUNT and COUNTA keep reversible counters; SUM and AVERAGE keep an exact
//! sum, so removals do not drift from a fresh build. MIN, MAX and
//! DISTINCTCOUNT keep a counted ordered multiset, so removing an extreme reads
//! the next one without a scan of the source rows.
//!
//! Group keys, their order and the numbers that aggregates count come from
//! [`crate::eval::analysis::grouping`], which `GROUPBY` and `PIVOTBY` share.
//! The output's report layout is in [`layout`].

mod cell_path;
mod layout;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHasher};

use crate::eval::analysis::grouping::{
    compare_group_values, key_part, range_number, KeyPart, TOTAL_LABEL,
};
use crate::eval::Wildcard;
use crate::float_text::NumberText;
use crate::pivot_calc::{CalcFormula, CalculatedField};
use crate::pivot_grouping::{automatic_date_parts, FieldGroup, GroupedSource};
use crate::pivot_show_as::{compare_by_value, ShowAs, ShowAsAxis, ShowAsGrid};
use crate::sorting::sort_indices_by;
use crate::store::pivot_output::MAX_PIVOT_OUTPUT_CELLS;
use crate::types::{FormulaError, Value};

/// The first field number of grouped fields in a definition: grouped field
/// `g` is `GROUP_FIELD_BASE + g`, past every source field (Excel's 16,384
/// columns), so a column added to the source does not renumber it. The
/// cache numbers it after the source's own fields.
pub(crate) const GROUP_FIELD_BASE: usize = 16_384;
/// The first field number of calculated fields on the wire: value field
/// `CALC_FIELD_BASE + c` shows calculated field `c`.
pub(crate) const CALC_FIELD_BASE: usize = 32_768;

pub(crate) use cell_path::{CellArea, CellPath};
use layout::{page_words, report_filters};
pub(crate) use layout::{Collapsed, ItemName, ItemOrder, LevelOptions, OutputOptions, PivotLayout};

/// Row and column groups one pivot may hold; more gives `#NUM!`.
pub(crate) const MAX_PIVOT_GROUPS: usize = 100_000;

/// A row outside the pivot: filtered out, or with an error in a key field.
const NO_GROUP: u32 = u32::MAX;
/// Value fields whose new contributions an in-place row update keeps on the
/// stack. A pivot with more updates its rows by leaving and entering their
/// groups.
const IN_PLACE_VALUES: usize = 8;
/// What moving one row in or out of its groups costs, in rows a build
/// groups: a move updates its pair at every level, a build its leaf pair
/// and rolls the levels up once. On 100,000 rows with three row fields and
/// one column field, a move cost about 1.5 times a build's row.
const MOVE_COST: usize = 2;
/// A cache whose filters keep fewer than one source row in this many is
/// built again rather than refiltered: the refilter pass tests every source
/// row, and on 100,000 rows a build of the tenth a slicer click keeps cost
/// less than that pass and the build after it.
const FEW_GROUPED_ROWS_DIVISOR: usize = 4;
/// Between the aggregation and the field in a value field's caption.
const CAPTION_JOIN: &str = " of ";
/// Group 0 of each axis is the grand total.
const ROOT: u32 = 0;

/// What a source row contributed to one value field, stored per row so an
/// edit can remove exactly the old contribution. A text payload is a
/// [`TextIds`] id for DISTINCTCOUNT and unused otherwise; an error payload
/// is its error slot.
const CONTRIBUTION_BLANK: u8 = 0;
const CONTRIBUTION_NUMBER: u8 = 1;
const CONTRIBUTION_TEXT: u8 = 2;
const CONTRIBUTION_BOOL: u8 = 3;
const CONTRIBUTION_ERROR: u8 = 4;

/// Multiset key tags. MIN and MAX store only numbers, so their keys sort in
/// numeric order; DISTINCTCOUNT counts keys of every tag.
const TAG_NUMBER: u8 = 0;
const TAG_TEXT: u8 = 1;
const TAG_BOOL: u8 = 2;

// Field types that [`source_fields`] reports for the field list: the one
// type of every nonblank value, blank for an empty field, or mixed.
const FIELD_BLANK: u8 = 0;
const FIELD_NUMBER: u8 = 1;
const FIELD_TEXT: u8 = 2;
const FIELD_BOOL: u8 = 3;
const FIELD_MIXED: u8 = 4;

/// How a value field combines the values of a group's source rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aggregation {
    Sum,
    Count,
    Average,
    Min,
    Max,
    CountA,
    DistinctCount,
    Product,
    StdDev,
    StdDevP,
    Var,
    VarP,
}

impl Aggregation {
    /// The wire code: SUM 0, COUNT 1, AVERAGE 2, MIN 3, MAX 4, COUNTA 5,
    /// DISTINCTCOUNT 6, PRODUCT 8, STDEV 9, STDEVP 10, VAR 11, VARP 12 (7
    /// marks a measure).
    pub(crate) const fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => Self::Sum,
            1 => Self::Count,
            2 => Self::Average,
            3 => Self::Min,
            4 => Self::Max,
            5 => Self::CountA,
            6 => Self::DistinctCount,
            8 => Self::Product,
            9 => Self::StdDev,
            10 => Self::StdDevP,
            11 => Self::Var,
            12 => Self::VarP,
            _ => return None,
        })
    }

    /// The caption prefix Excel gives a value field: `StdDev` in "`StdDev`
    /// of Sales".
    const fn caption(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count | Self::CountA => "Count",
            Self::Average => "Average",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::DistinctCount => "Distinct Count",
            Self::Product => "Product",
            Self::StdDev => "StdDev",
            Self::StdDevP => "StdDevp",
            Self::Var => "Var",
            Self::VarP => "Varp",
        }
    }

    /// COUNT skips errors and COUNTA counts them, as the worksheet functions
    /// do; every other aggregate shows the first error of its rows.
    const fn shows_errors(self) -> bool {
        !matches!(self, Self::Count | Self::CountA)
    }

    /// PRODUCT and the deviations read every number, so they keep them all
    /// like MIN and MAX: removing a row then needs no division or
    /// cancellation that would drift from a fresh build.
    const fn keeps_multiset(self) -> bool {
        matches!(
            self,
            Self::Min
                | Self::Max
                | Self::DistinctCount
                | Self::Product
                | Self::StdDev
                | Self::StdDevP
                | Self::Var
                | Self::VarP
        )
    }

    /// SUM and AVERAGE read the exact sum; the deviations take their mean
    /// from it.
    const fn keeps_sum(self) -> bool {
        matches!(
            self,
            Self::Sum | Self::Average | Self::StdDev | Self::StdDevP | Self::Var | Self::VarP
        )
    }
}

/// One value field of a pivot: the source field it aggregates, how, and an
/// optional caption that replaces the generated "Sum of Field".
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PivotValue {
    pub(crate) field: usize,
    pub(crate) aggregation: Aggregation,
    pub(crate) name: Option<String>,
    /// Saved measure identity; measure values keep no row contributions.
    pub(crate) measure: Option<String>,
    /// How the value cells show the aggregate (Show Values As); `None`
    /// shows it as it is, and keeps the common value field small.
    pub(crate) show_as: Option<Box<ShowAs>>,
}

impl PivotValue {
    /// The calculated field this value shows, when calculated fields are
    /// numbered from `first`: [`CALC_FIELD_BASE`] in a saved definition,
    /// after the source's and grouped fields in a cache. It keeps no row
    /// contributions.
    pub(crate) fn calculated(&self, first: usize) -> Option<usize> {
        self.measure
            .is_none()
            .then(|| self.field.checked_sub(first))
            .flatten()
    }
}

/// The one letter whose lowercase depends on its neighbors: `to_lowercase`
/// folds it to a final sigma at the end of a word.
const CAPITAL_SIGMA: char = 'Σ';

/// Writes the case fold of `text` into `folded`, equal to
/// `text.to_lowercase()` (the fold group keys use) but into a reused buffer,
/// so a row check allocates nothing. ASCII text, the common case, folds byte
/// by byte without decoding characters.
fn fold_case(text: &str, folded: &mut String) {
    folded.clear();
    if text.is_ascii() {
        folded.push_str(text);
        folded.make_ascii_lowercase();
    } else if text.contains(CAPITAL_SIGMA) {
        // Only the whole-string mapping knows a sigma's context; every other
        // letter folds the same one at a time.
        folded.push_str(&text.to_lowercase());
    } else {
        folded.extend(text.chars().flat_map(char::to_lowercase));
    }
}

/// A keep-list: a row stays when its value equals one of `keep`.
#[derive(Clone, Debug)]
pub(crate) struct PivotFilter {
    pub(crate) field: usize,
    keep: Vec<Value>,
    /// Indices into `keep` by key bucket, built once so checking a row costs
    /// one bucket lookup instead of a scan of every kept value. Kept values
    /// that cannot be keys (errors) match no row, so no bucket holds them.
    buckets: FxHashMap<KeyPart, Vec<usize>>,
    /// The buckets of nonempty text, by case fold, kept apart so a text row
    /// looks up its borrowed fold instead of building an owned key.
    text_buckets: FxHashMap<String, Vec<usize>>,
}

/// The buckets derive from `keep`, so the keep-list alone decides equality,
/// which decides whether a redefined pivot keeps its cache.
impl PartialEq for PivotFilter {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.keep == other.keep
    }
}

impl PivotFilter {
    pub(crate) fn new(field: usize, keep: Vec<Value>) -> Self {
        let mut buckets: FxHashMap<KeyPart, Vec<usize>> = FxHashMap::default();
        let mut text_buckets: FxHashMap<String, Vec<usize>> = FxHashMap::default();
        for (index, kept) in keep.iter().enumerate() {
            match key_part(kept) {
                Ok(KeyPart::Text(folded)) => text_buckets.entry(folded).or_default().push(index),
                Ok(part) => buckets.entry(part).or_default().push(index),
                Err(_) => {}
            }
        }

        Self {
            field,
            keep,
            buckets,
            text_buckets,
        }
    }

    /// Whether `value` passes; `folded` is a reused case-fold buffer.
    pub(crate) fn keeps(&self, value: &Value, folded: &mut String) -> bool {
        let indices = match value {
            Value::Text(text) if !text.is_empty() => {
                fold_case(text, folded);
                self.text_buckets.get(folded.as_str())
            }
            Value::Text(_) | Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
                match key_part(value) {
                    Ok(part) => self.buckets.get(&part),
                    Err(_) => return false,
                }
            }
        };

        // Equal keys share a bucket, but a bucket may also hold unequal
        // values (blank, zero, FALSE and empty text share one), so compare
        // within it.
        indices.is_some_and(|bucket| {
            bucket
                .iter()
                .any(|&index| compare_group_values(&self.keep[index], value).is_eq())
        })
    }

    fn retained_bytes(&self) -> usize {
        let bucket_entry = size_of::<Vec<usize>>() + 1;
        let indices = |indices: &Vec<usize>| indices.capacity() * size_of::<usize>();
        self.keep.capacity() * size_of::<Value>()
            + text_bytes(&self.keep)
            + self.buckets.capacity() * (size_of::<KeyPart>() + bucket_entry)
            + self.buckets.values().map(indices).sum::<usize>()
            + self.text_buckets.capacity() * (size_of::<String>() + bucket_entry)
            + self
                .text_buckets
                .iter()
                .map(|(text, bucket)| text.capacity() + indices(bucket))
                .sum::<usize>()
    }
}

/// Excel's Date Filters Between, as a timeline sets it: keeps the source
/// rows whose value is a date serial on a day from `start` through `end`,
/// times of day included. Text, blanks and errors never pass.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DateFilter {
    pub(crate) field: usize,
    /// Serial of the first day kept.
    pub(crate) start: f64,
    /// Serial of the last day kept.
    pub(crate) end: f64,
}

impl DateFilter {
    fn keeps(&self, value: &Value) -> bool {
        // A date serial counts days, so the day after `end` starts one later.
        matches!(value, Value::Number(number) if *number >= self.start && *number < self.end + 1.0)
    }
}

/// The caption Excel shows for a blank item, which label filters match.
const BLANK_CAPTION: &str = "(blank)";

/// The label of the grand-total row and column, as Excel shows it.
const GRAND_TOTAL_LABEL: &str = "Grand Total";

/// The header caption above the row labels in a compact layout.
const ROW_LABELS_CAPTION: &str = "Row Labels";

/// The header caption above the column labels in a compact layout.
const COLUMN_LABELS_CAPTION: &str = "Column Labels";

/// What a label filter asks of an item's caption.
#[derive(Clone, Debug)]
enum LabelRule {
    /// Equals, Begins With, Ends With and Contains: a whole-caption Excel
    /// wildcard pattern (`*`, `?`, `~`), compared without case.
    Pattern(Rc<Wildcard>),
    /// Greater Than, or Greater Than Or Equal To with `inclusive`.
    Above { bound: Value, inclusive: bool },
    /// Less Than, or Less Than Or Equal To with `inclusive`.
    Below { bound: Value, inclusive: bool },
    /// Between, both ends included.
    Between(Value, Value),
}

/// Excel's Label Filters condition on one row or column field: a source row
/// stays when its item passes. A "does not" condition is its positive rule
/// with `negated`. Order conditions compare as the axis sorts its items.
#[derive(Clone, Debug)]
pub(crate) struct LabelFilter {
    pub(crate) field: usize,
    rule: LabelRule,
    negated: bool,
    /// The wire operator and operands, which alone decide equality, as the
    /// rule derives from them.
    op: u32,
    operands: [Value; 2],
}

impl PartialEq for LabelFilter {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.op == other.op && self.operands == other.operands
    }
}

/// Label filter operators on the wire, in pairs of a rule and its negation:
/// equals, begins with, ends with, contains, greater than, greater than or
/// equal to, less than, less than or equal to (whose negations are the
/// other order rules, so they have none), between.
const LABEL_EQUALS: u32 = 0;
const LABEL_NOT_EQUALS: u32 = 1;
const LABEL_BEGINS_WITH: u32 = 2;
const LABEL_NOT_BEGINS_WITH: u32 = 3;
const LABEL_ENDS_WITH: u32 = 4;
const LABEL_NOT_ENDS_WITH: u32 = 5;
const LABEL_CONTAINS: u32 = 6;
const LABEL_NOT_CONTAINS: u32 = 7;
const LABEL_GREATER: u32 = 8;
const LABEL_GREATER_OR_EQUAL: u32 = 9;
const LABEL_LESS: u32 = 10;
const LABEL_LESS_OR_EQUAL: u32 = 11;
const LABEL_BETWEEN: u32 = 12;
const LABEL_NOT_BETWEEN: u32 = 13;

/// The caption text of an item: its text, a number in General, TRUE or
/// FALSE, or Excel's "(blank)".
fn caption_text(value: &Value) -> Cow<'_, str> {
    match value {
        Value::Text(text) if !text.is_empty() => Cow::Borrowed(text),
        Value::Number(number) => Cow::Owned(NumberText::of(*number).as_str().to_owned()),
        Value::Bool(true) => Cow::Borrowed("TRUE"),
        Value::Bool(false) => Cow::Borrowed("FALSE"),
        Value::Text(_) | Value::Blank | Value::Error(_) => Cow::Borrowed(BLANK_CAPTION),
    }
}

impl LabelFilter {
    /// The filter of wire operator `op` on `field`; `None` for an unknown
    /// operator or a pattern too long to parse. Text conditions read the
    /// first operand's caption as the pattern.
    pub(crate) fn new(field: usize, op: u32, operands: [Value; 2]) -> Option<Self> {
        let pattern = |prefix: &str, suffix: &str| -> Option<LabelRule> {
            let text = caption_text(&operands[0]);
            let wildcard = Wildcard::parse(&format!("{prefix}{text}{suffix}")).ok()?;
            Some(LabelRule::Pattern(Rc::new(wildcard)))
        };
        let rule = match op {
            LABEL_EQUALS | LABEL_NOT_EQUALS => pattern("", "")?,
            LABEL_BEGINS_WITH | LABEL_NOT_BEGINS_WITH => pattern("", "*")?,
            LABEL_ENDS_WITH | LABEL_NOT_ENDS_WITH => pattern("*", "")?,
            LABEL_CONTAINS | LABEL_NOT_CONTAINS => pattern("*", "*")?,
            LABEL_GREATER | LABEL_GREATER_OR_EQUAL => LabelRule::Above {
                bound: operands[0].clone(),
                inclusive: op == LABEL_GREATER_OR_EQUAL,
            },
            LABEL_LESS | LABEL_LESS_OR_EQUAL => LabelRule::Below {
                bound: operands[0].clone(),
                inclusive: op == LABEL_LESS_OR_EQUAL,
            },
            LABEL_BETWEEN | LABEL_NOT_BETWEEN => {
                LabelRule::Between(operands[0].clone(), operands[1].clone())
            }
            _ => return None,
        };
        let negated = matches!(
            op,
            LABEL_NOT_EQUALS
                | LABEL_NOT_BEGINS_WITH
                | LABEL_NOT_ENDS_WITH
                | LABEL_NOT_CONTAINS
                | LABEL_NOT_BETWEEN
        );
        Some(Self {
            field,
            rule,
            negated,
            op,
            operands,
        })
    }

    /// Whether the item `value` passes.
    fn keeps(&self, value: &Value) -> bool {
        let passes = match &self.rule {
            LabelRule::Pattern(pattern) => pattern.matches_with_case(&caption_text(value), false),
            LabelRule::Above { bound, inclusive } => {
                let order = compare_group_values(value, bound);
                order.is_gt() || (*inclusive && order.is_eq())
            }
            LabelRule::Below { bound, inclusive } => {
                let order = compare_group_values(value, bound);
                order.is_lt() || (*inclusive && order.is_eq())
            }
            LabelRule::Between(low, high) => {
                compare_group_values(value, low).is_ge()
                    && compare_group_values(value, high).is_le()
            }
        };
        passes != self.negated
    }
}

/// How Excel's Top 10 filter counts: items, a percent of the parent's
/// total, or a running sum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TopBy {
    Items,
    Percent,
    Sum,
}

/// What a value filter asks of an item's aggregate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ValueRule {
    Equal(f64),
    NotEqual(f64),
    Greater(f64),
    GreaterOrEqual(f64),
    Less(f64),
    LessOrEqual(f64),
    /// Both ends included.
    Between(f64, f64),
    NotBetween(f64, f64),
    /// Excel's Top 10: the largest items (or the smallest, `bottom`) among
    /// their siblings, `count` of them or up to `count` percent or sum.
    Top {
        bottom: bool,
        by: TopBy,
        count: f64,
    },
}

impl ValueRule {
    /// The rule of wire operator `op` with operands `first` and `second`:
    /// 0 to 7 compare (equal, not equal, greater, greater or equal, less,
    /// less or equal, between, not between); 8 to 10 keep the top items,
    /// percent or sum and 11 to 13 the bottom ones.
    pub(crate) fn from_code(op: u32, first: f64, second: f64) -> Option<Self> {
        let top = |bottom: bool, by: TopBy| Self::Top {
            bottom,
            by,
            count: first,
        };
        Some(match op {
            0 => Self::Equal(first),
            1 => Self::NotEqual(first),
            2 => Self::Greater(first),
            3 => Self::GreaterOrEqual(first),
            4 => Self::Less(first),
            5 => Self::LessOrEqual(first),
            6 => Self::Between(first.min(second), first.max(second)),
            7 => Self::NotBetween(first.min(second), first.max(second)),
            8 => top(false, TopBy::Items),
            9 => top(false, TopBy::Percent),
            10 => top(false, TopBy::Sum),
            11 => top(true, TopBy::Items),
            12 => top(true, TopBy::Percent),
            13 => top(true, TopBy::Sum),
            _ => return None,
        })
    }

    /// Whether a comparison keeps `number`; a Top 10 rule ranks siblings
    /// instead (see [`keep_top`]).
    fn compares(self, number: f64) -> bool {
        match self {
            Self::Equal(operand) => number == operand,
            Self::NotEqual(operand) => number != operand,
            Self::Greater(operand) => number > operand,
            Self::GreaterOrEqual(operand) => number >= operand,
            Self::Less(operand) => number < operand,
            Self::LessOrEqual(operand) => number <= operand,
            Self::Between(low, high) => number >= low && number <= high,
            Self::NotBetween(low, high) => number < low || number > high,
            Self::Top { .. } => true,
        }
    }
}

/// Excel's Value Filters on one row or column field: an item stays when its
/// aggregate of value field `slot` (in output order) passes `rule`. Items
/// are compared with their siblings under one parent item, and totals then
/// count only the items that stay, as in Excel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueFilter {
    pub(crate) field: usize,
    pub(crate) slot: usize,
    pub(crate) rule: ValueRule,
}

/// One item of a value-filtered field: its axis group, that group's parent,
/// and its aggregate when it is a number.
struct RankedItem {
    parent: u32,
    group: u32,
    number: Option<f64>,
}

/// The items of one value-filtered field, and whether the field groups the rows.
struct RankedField {
    on_rows: bool,
    items: Vec<RankedItem>,
}

/// Marks in `hidden` the groups of `items` that `rule` leaves out. A Top 10
/// rule ranks each item among its siblings under one parent. An item
/// without a number never stays.
fn hide_failing(items: &mut [RankedItem], rule: ValueRule, hidden: &mut [bool]) {
    let ValueRule::Top { bottom, by, count } = rule else {
        for item in items.iter() {
            hidden[item.group as usize] |= !item.number.is_some_and(|number| rule.compares(number));
        }
        return;
    };
    items.sort_by(|first, second| {
        first
            .parent
            .cmp(&second.parent)
            .then_with(|| match (first.number, second.number) {
                (Some(low), Some(high)) if bottom => low.total_cmp(&high),
                (Some(low), Some(high)) => high.total_cmp(&low),
                (low, high) => high.is_some().cmp(&low.is_some()),
            })
    });
    for siblings in items.chunk_by(|left, right| left.parent == right.parent) {
        keep_top(siblings, by, count, hidden);
    }
}

/// Marks in `hidden` the ranked `siblings` a Top 10 rule leaves out: all
/// but the first `count` items, or the items after the running total
/// reaches `count` (a sum) or `count` percent of the siblings' total.
fn keep_top(siblings: &[RankedItem], by: TopBy, count: f64, hidden: &mut [bool]) {
    let total: f64 = siblings.iter().filter_map(|item| item.number).sum();
    let limit = match by {
        TopBy::Items => count.floor(),
        TopBy::Percent => total.abs() * count / 100.0,
        TopBy::Sum => count,
    };
    let mut reached = 0.0;
    for (rank, item) in siblings.iter().enumerate() {
        let Some(number) = item.number else {
            hidden[item.group as usize] = true;
            continue;
        };
        let keeps = match by {
            TopBy::Items => (rank as f64) < limit,
            TopBy::Percent | TopBy::Sum => reached < limit,
        };
        reached += number.abs();
        hidden[item.group as usize] |= !keeps;
    }
}

/// Sort by values on one axis level: its items ordered by value field
/// `slot`'s aggregate in the item of the other axis that `path` names
/// (outer keys first; empty for the Grand Total), as Excel's Sort Smallest
/// to Largest or Largest to Smallest on a value cell orders them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueSort {
    pub(crate) on_rows: bool,
    /// The sorted level, 0 for the outer field.
    pub(crate) level: usize,
    pub(crate) slot: usize,
    pub(crate) path: Vec<Value>,
    pub(crate) descending: bool,
}

/// What a pivot table shows: its row and column fields, value fields,
/// filters, sort directions and layout options. The source and anchor are
/// the store's; this is all the cache needs to group and aggregate.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PivotDefinition {
    pub(crate) rows: Vec<usize>,
    pub(crate) columns: Vec<usize>,
    pub(crate) values: Vec<PivotValue>,
    pub(crate) filters: Vec<PivotFilter>,
    /// Date ranges that limit which source rows contribute.
    pub(crate) date_filters: Vec<DateFilter>,
    /// Label filters on row and column fields.
    pub(crate) label_filters: Vec<LabelFilter>,
    /// Value filters on row and column fields.
    pub(crate) value_filters: Vec<ValueFilter>,
    /// Sort direction of each row level; `true` is descending.
    pub(crate) row_descending: Vec<bool>,
    pub(crate) column_descending: Vec<bool>,
    pub(crate) row_totals: bool,
    pub(crate) column_totals: bool,
    /// Report layout, subtotals and captions.
    pub(crate) options: OutputOptions,
    /// Grouped fields, numbered from [`GROUP_FIELD_BASE`] in the lists above.
    pub(crate) groups: Vec<FieldGroup>,
    /// Calculated fields, which value fields name by `calculated`.
    pub(crate) calculated: Vec<CalculatedField>,
    /// Levels whose items sort by a value field instead of their labels.
    pub(crate) value_sorts: Vec<ValueSort>,
}

impl PivotDefinition {
    /// Whether any keep-list, date range or label filter limits the rows.
    const fn has_row_filters(&self) -> bool {
        !self.filters.is_empty() || !self.date_filters.is_empty() || !self.label_filters.is_empty()
    }

    /// Every source field the cache reads, grouped fields' base fields
    /// included, so a source narrower than this is invalid.
    pub(crate) fn max_field(&self) -> Option<usize> {
        self.rows
            .iter()
            .chain(&self.columns)
            .chain(
                self.values
                    .iter()
                    .filter(|value| value.calculated(CALC_FIELD_BASE).is_none())
                    .map(|value| &value.field),
            )
            .chain(self.filters.iter().map(|filter| &filter.field))
            .chain(self.date_filters.iter().map(|filter| &filter.field))
            .copied()
            .filter(|&field| field < GROUP_FIELD_BASE)
            .chain(self.groups.iter().map(FieldGroup::base))
            .max()
    }

    /// Whether `other` differs from this definition in its row filters
    /// alone: keep-lists, date ranges and label filters.
    pub(crate) fn same_but_row_filters(&self, other: &Self) -> bool {
        // Named field by field, so a new field must say which side it is on.
        let Self {
            rows,
            columns,
            values,
            filters: _,
            date_filters: _,
            label_filters: _,
            value_filters,
            row_descending,
            column_descending,
            row_totals,
            column_totals,
            options,
            groups,
            calculated,
            value_sorts,
        } = self;
        *rows == other.rows
            && *columns == other.columns
            && *values == other.values
            && *value_filters == other.value_filters
            && *row_descending == other.row_descending
            && *column_descending == other.column_descending
            && *row_totals == other.row_totals
            && *column_totals == other.column_totals
            && *options == other.options
            && *groups == other.groups
            && *calculated == other.calculated
            && *value_sorts == other.value_sorts
    }

    /// Whether a source edit rebuilds the cache instead of updating it: an
    /// automatic grouping bound moves every key, and a calculated field resolves its names against
    /// the headers, so an edit that changes them (`headers_changed`)
    /// resolves them again.
    pub(crate) fn rebuilds_on_edit(&self, headers_changed: bool) -> bool {
        (headers_changed && !self.calculated.is_empty())
            || self.groups.iter().any(FieldGroup::has_auto_bounds)
    }

    /// The definition with grouped field `GROUP_FIELD_BASE + g` numbered
    /// `width + g`, after a source of `width` fields, as a
    /// [`GroupedSource`] reads it, and calculated field `c`'s value fields
    /// numbered after the grouped ones, where the cache keeps their names.
    fn with_grouped_fields(&self, width: usize) -> Self {
        let renumber = |field: &mut usize| {
            if *field >= GROUP_FIELD_BASE {
                *field = *field - GROUP_FIELD_BASE + width;
            }
        };
        let mut definition = self.clone();
        definition.rows.iter_mut().for_each(&renumber);
        definition.columns.iter_mut().for_each(&renumber);
        for value in &mut definition.values {
            match value.calculated(CALC_FIELD_BASE) {
                Some(calculated) => value.field = width + self.groups.len() + calculated,
                None => renumber(&mut value.field),
            }
        }
        for filter in &mut definition.filters {
            renumber(&mut filter.field);
        }
        for filter in &mut definition.date_filters {
            renumber(&mut filter.field);
        }
        for filter in &mut definition.label_filters {
            renumber(&mut filter.field);
        }
        for filter in &mut definition.value_filters {
            renumber(&mut filter.field);
        }
        let options = &mut definition.options;
        for (field, _) in &mut options.field_names {
            renumber(field);
        }
        for name in &mut options.item_names {
            renumber(&mut name.field);
        }
        for collapsed in &mut options.collapsed {
            renumber(&mut collapsed.field);
        }
        for order in &mut options.item_orders {
            renumber(&mut order.field);
        }
        definition
    }

    /// Heap bytes the definition owns: field lists, value names and filter keeps.
    pub(crate) fn retained_bytes(&self) -> usize {
        (self.rows.capacity() + self.columns.capacity()) * size_of::<usize>()
            + value_bytes(&self.values)
            + self.filters.capacity() * size_of::<PivotFilter>()
            + self
                .filters
                .iter()
                .map(PivotFilter::retained_bytes)
                .sum::<usize>()
            + self.row_descending.capacity()
            + self.column_descending.capacity()
            + self.date_filters.capacity() * size_of::<DateFilter>()
            + self.label_filters.capacity() * size_of::<LabelFilter>()
            + self.value_filters.capacity() * size_of::<ValueFilter>()
            + self.groups.capacity() * size_of::<FieldGroup>()
            + self
                .calculated
                .iter()
                .map(|field| field.name.capacity() + field.formula.capacity())
                .sum::<usize>()
            + self.value_sorts.capacity() * size_of::<ValueSort>()
            + self.options.retained_bytes()
    }
}

/// Heap bytes of a value-field list: its entries, names and measure IDs.
fn value_bytes(values: &Vec<PivotValue>) -> usize {
    values.capacity() * size_of::<PivotValue>()
        + values
            .iter()
            .flat_map(|value| [&value.name, &value.measure])
            .filter_map(Option::as_ref)
            .map(String::capacity)
            .sum::<usize>()
}

fn text_bytes(values: &[Value]) -> usize {
    values
        .iter()
        .map(|value| match value {
            Value::Text(text) => text.len(),
            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
        })
        .sum()
}

/// The data rows of a pivot source. Row 0 is the first row below the header.
pub(crate) trait PivotSource {
    fn rows(&self) -> usize;
    fn width(&self) -> usize;
    fn header(&self, field: usize) -> Value;
    fn value(&self, row: usize, field: usize) -> Value;
}

struct AxisGroup {
    /// The key of the group's first source row, as `PIVOTBY` shows it.
    label: Value,
    /// The source row `label` came from.
    donor: u32,
    parent: u32,
    depth: u32,
    /// Source rows in the group; a group with none is removed.
    rows: u32,
    /// Next group whose key has the same hash.
    next_same_hash: u32,
}

/// The groups of one axis: a tree whose level `n` groups rows by the first
/// `n` axis fields, with the grand total at the root.
struct Axis {
    width: usize,
    groups: Vec<AxisGroup>,
    by_hash: FxHashMap<u64, u32>,
    free: Vec<u32>,
    live: usize,
}

fn key_hash(parent: u32, part: &KeyPart) -> u64 {
    let mut hasher = FxHasher::default();
    parent.hash(&mut hasher);
    part.hash(&mut hasher);
    hasher.finish()
}

impl Axis {
    fn new(width: usize) -> Self {
        Self {
            width,
            groups: vec![AxisGroup {
                label: Value::Blank,
                donor: NO_GROUP,
                parent: NO_GROUP,
                depth: 0,
                rows: 0,
                next_same_hash: NO_GROUP,
            }],
            by_hash: FxHashMap::default(),
            free: Vec::new(),
            live: 0,
        }
    }

    /// Counts source `row` in its group at every level, creating missing
    /// groups. A row before a group's donor, or the donor itself, sets its
    /// label. The caller checked that no key is an error. Returns the leaf
    /// group and whether a group was created or relabeled.
    fn enter(&mut self, keys: &[Value], row: u32) -> (u32, bool) {
        self.groups[ROOT as usize].rows += 1;
        let mut parent = ROOT;
        let mut changed = false;
        for (level, value) in keys.iter().enumerate() {
            // The caller reported key errors before grouping, so no key here is one.
            let part = key_part(value).unwrap_or(KeyPart::Zero);
            let hash = key_hash(parent, &part);
            let group = if let Some(group) = self.find(parent, hash, value) {
                let entry = &mut self.groups[group as usize];
                if row <= entry.donor && entry.label != *value {
                    // Equal keys keep one hash, so relabeling keeps the
                    // group in its chain.
                    entry.label = value.clone();
                    changed = true;
                }
                entry.donor = entry.donor.min(row);
                group
            } else {
                changed = true;
                self.insert(parent, hash, value.clone(), level as u32 + 1, row)
            };
            self.groups[group as usize].rows += 1;
            parent = group;
        }
        (parent, changed)
    }

    fn find(&self, parent: u32, hash: u64, value: &Value) -> Option<u32> {
        let mut group = *self.by_hash.get(&hash)?;
        while group != NO_GROUP {
            let candidate = &self.groups[group as usize];
            if candidate.parent == parent && compare_group_values(&candidate.label, value).is_eq() {
                return Some(group);
            }
            group = candidate.next_same_hash;
        }
        None
    }

    fn insert(&mut self, parent: u32, hash: u64, label: Value, depth: u32, donor: u32) -> u32 {
        let next_same_hash = self.by_hash.get(&hash).copied().unwrap_or(NO_GROUP);
        let group = AxisGroup {
            label,
            donor,
            parent,
            depth,
            rows: 0,
            next_same_hash,
        };

        let index = if let Some(index) = self.free.pop() {
            self.groups[index as usize] = group;
            index
        } else {
            self.groups.push(group);
            (self.groups.len() - 1) as u32
        };

        self.by_hash.insert(hash, index);
        self.live += 1;
        index
    }

    /// Uncounts source `row` from `leaf` up to the root. `kept` is the leaf
    /// the row entered again, if any; groups on its path still hold the row.
    /// Pushes each surviving group that lost its label row to `orphans`,
    /// with that row. Returns whether a group lost its last row and was
    /// removed.
    fn leave(&mut self, leaf: u32, row: u32, kept: u32, orphans: &mut Vec<(u32, u32)>) -> bool {
        let mut group = leaf;
        let mut removed = false;
        loop {
            let still_holds_row = kept != NO_GROUP
                && group != ROOT
                && self.ancestor(kept, self.groups[group as usize].depth) == group;
            let entry = &mut self.groups[group as usize];
            entry.rows -= 1;
            if group == ROOT {
                return removed;
            }
            let parent = entry.parent;
            if entry.rows == 0 {
                self.remove(group);
                removed = true;
            } else if entry.donor == row && !still_holds_row {
                orphans.push((group, row));
            }
            group = parent;
        }
    }

    /// Gives each orphaned group its first remaining member as label row, as
    /// `PIVOTBY` labels a group by its first row. Every row has its final
    /// group, so leaves and source values agree. All members follow the old
    /// label row, so the walk reads only the in-memory `leaves` up to the
    /// next member, and one source value per group. Returns whether a label
    /// changed.
    fn adopt_donors(
        &mut self,
        orphans: &[(u32, u32)],
        leaves: &[u32],
        fields: &[usize],
        source: &impl PivotSource,
    ) -> bool {
        let mut relabeled = false;
        for &(group, old_donor) in orphans {
            // A later leave emptied the group (its slot may since hold a new
            // group with another label row), or a lower row entered and
            // named it: nothing to find.
            let entry = &self.groups[group as usize];
            if entry.rows == 0 || entry.donor != old_donor {
                continue;
            }
            let depth = entry.depth;
            let start = old_donor as usize + 1;
            let next = if depth as usize == self.width {
                // A leaf group's members are the rows whose leaf it is: one
                // comparison per row, where walking each row's ancestors
                // costs a parent chain. Leaf groups have the most rows
                // between members, so this is the longest scan.
                leaves
                    .get(start..)
                    .and_then(|rest| rest.iter().position(|&leaf| leaf == group))
                    .map(|offset| start + offset)
            } else {
                (start..leaves.len()).find(|&row| {
                    leaves[row] != NO_GROUP && self.ancestor(leaves[row], depth) == group
                })
            };
            // A surviving group has a member after its old label row.
            let Some(donor) = next else {
                continue;
            };

            // The donor is a member, so its key equals the group's and the
            // group keeps its hash chain.
            let label = source.value(donor, fields[depth as usize - 1]);
            let entry = &mut self.groups[group as usize];
            entry.donor = donor as u32;
            if entry.label != label {
                entry.label = label;
                relabeled = true;
            }
        }
        relabeled
    }

    fn remove(&mut self, group: u32) {
        let entry = &self.groups[group as usize];
        // A group's label is one of its rows' keys, never an error.
        let part = key_part(&entry.label).unwrap_or(KeyPart::Zero);
        let hash = key_hash(entry.parent, &part);
        let next = entry.next_same_hash;

        // Unlink the group from its hash chain.
        if self.by_hash.get(&hash) == Some(&group) {
            if next == NO_GROUP {
                self.by_hash.remove(&hash);
            } else {
                self.by_hash.insert(hash, next);
            }
        } else if let Some(&head) = self.by_hash.get(&hash) {
            let mut previous = head;
            while self.groups[previous as usize].next_same_hash != group {
                previous = self.groups[previous as usize].next_same_hash;
            }
            self.groups[previous as usize].next_same_hash = next;
        }

        let entry = &mut self.groups[group as usize];
        entry.label = Value::Blank;
        entry.parent = NO_GROUP;
        entry.next_same_hash = NO_GROUP;
        self.free.push(group);
        self.live -= 1;
    }

    /// Whether `keys`, one per level, still select `leaf` and its ancestors
    /// for `row`, a member of them, and leave each label as it is: entering
    /// the row again would change nothing.
    fn selects(&self, leaf: u32, keys: &[Value], row: u32) -> bool {
        let mut group = leaf;
        for key in keys.iter().rev() {
            let entry = &self.groups[group as usize];
            let same = if entry.donor == row {
                entry.label == *key
            } else {
                key_part(key).is_ok() && compare_group_values(&entry.label, key).is_eq()
            };
            if !same {
                return false;
            }
            group = entry.parent;
        }
        true
    }

    /// `group` and its ancestors, the root last.
    fn path(&self, mut group: u32, path: &mut Vec<u32>) {
        path.clear();
        loop {
            path.push(group);
            if group == ROOT {
                return;
            }
            group = self.groups[group as usize].parent;
        }
    }

    fn ancestor(&self, mut group: u32, depth: u32) -> u32 {
        while self.groups[group as usize].depth > depth {
            group = self.groups[group as usize].parent;
        }
        group
    }

    /// The label of `group` in the header cell of axis level `level`: its own
    /// key or an ancestor's, `Total` just below a subtotal, `Grand Total` for
    /// the root, or blank.
    fn level_label(&self, group: u32, level: usize) -> Value {
        let depth = self.groups[group as usize].depth as usize;
        if level < depth {
            self.groups[self.ancestor(group, level as u32 + 1) as usize]
                .label
                .clone()
        } else if level == depth {
            Value::text(if depth == 0 {
                GRAND_TOTAL_LABEL
            } else {
                TOTAL_LABEL
            })
        } else {
            Value::Blank
        }
    }

    /// Whether `group` or one of its ancestors is marked in `hidden`.
    fn hides(&self, mut group: u32, hidden: &[bool]) -> bool {
        while group != ROOT && group != NO_GROUP {
            if hidden[group as usize] {
                return true;
            }
            group = self.groups[group as usize].parent;
        }
        false
    }

    /// The displayed groups in output order. Siblings sort by key in the
    /// level's direction, or by value on a level `order` sorts by value.
    /// `subtotals_first` puts each subtotal before its children (compact
    /// rows), otherwise after them. With `include_root`, the grand total is
    /// last. An axis without fields has only the root.
    fn ordered(
        &self,
        order: &AxisOrder<'_>,
        include_subtotals: bool,
        subtotals_first: bool,
        include_root: bool,
    ) -> Vec<u32> {
        if self.width == 0 {
            return vec![ROOT];
        }

        let mut children: Vec<u32> = (1..self.groups.len() as u32)
            .filter(|&group| self.groups[group as usize].rows > 0)
            .collect();
        sort_indices_by(&mut children, &mut |left, right| {
            let (left_group, right_group) =
                (&self.groups[left as usize], &self.groups[right as usize]);
            left_group
                .parent
                .cmp(&right_group.parent)
                .then_with(|| order.compare(left, right, left_group, right_group))
        });

        // Children of one parent are adjacent after the sort.
        let mut spans: FxHashMap<u32, Range<u32>> = FxHashMap::default();
        for (position, &group) in children.iter().enumerate() {
            let parent = self.groups[group as usize].parent;
            spans
                .entry(parent)
                .and_modify(|span| span.end = position as u32 + 1)
                .or_insert(position as u32..position as u32 + 1);
        }

        let mut order = Vec::with_capacity(children.len() + 1);
        let mut stack: Vec<(u32, u32)> =
            vec![(ROOT, spans.get(&ROOT).map_or(0, |span| span.start))];
        while let Some(&mut (group, ref mut cursor)) = stack.last_mut() {
            let end = spans.get(&group).map_or(0, |span| span.end);
            if *cursor < end {
                let child = children[*cursor as usize];
                *cursor += 1;
                let depth = self.groups[child as usize].depth as usize;
                if subtotals_first && (depth == self.width || include_subtotals) {
                    order.push(child);
                }
                stack.push((child, spans.get(&child).map_or(0, |span| span.start)));
                continue;
            }
            stack.pop();
            let depth = self.groups[group as usize].depth as usize;
            if group != ROOT && !subtotals_first && (depth == self.width || include_subtotals) {
                order.push(group);
            }
        }
        if include_root {
            order.push(ROOT);
        }
        order
    }

    fn retained_bytes(&self) -> usize {
        self.groups.capacity() * size_of::<AxisGroup>()
            + self.by_hash.capacity() * (size_of::<u64>() + size_of::<u32>() + 1)
            + self.free.capacity() * size_of::<u32>()
            + self
                .groups
                .iter()
                .map(|group| match &group.label {
                    Value::Text(text) => text.len(),
                    Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
                })
                .sum::<usize>()
    }
}

/// Distinct text keys of DISTINCTCOUNT fields, case-folded and counted, so a
/// row's contribution stores a small id instead of its text.
#[derive(Default)]
struct TextIds {
    ids: FxHashMap<Rc<str>, u32>,
    texts: Vec<Option<Rc<str>>>,
    uses: Vec<u32>,
    free: Vec<u32>,
}

impl TextIds {
    /// The id of `folded`, a case fold from [`fold_case`].
    fn acquire(&mut self, folded: &str) -> u32 {
        if let Some(&id) = self.ids.get(folded) {
            self.uses[id as usize] += 1;
            return id;
        }

        let shared: Rc<str> = Rc::from(folded);
        let id = if let Some(id) = self.free.pop() {
            self.texts[id as usize] = Some(Rc::clone(&shared));
            self.uses[id as usize] = 1;
            id
        } else {
            self.texts.push(Some(Rc::clone(&shared)));
            self.uses.push(1);
            (self.texts.len() - 1) as u32
        };

        self.ids.insert(shared, id);
        id
    }

    fn release(&mut self, id: u32) {
        let uses = &mut self.uses[id as usize];
        *uses -= 1;
        if *uses == 0 {
            if let Some(text) = self.texts[id as usize].take() {
                self.ids.remove(&text);
            }
            self.free.push(id);
        }
    }

    fn retained_bytes(&self) -> usize {
        self.ids.capacity() * (size_of::<Rc<str>>() + size_of::<u32>() + 1)
            + self.texts.capacity() * size_of::<Option<Rc<str>>>()
            + self.uses.capacity() * size_of::<u32>()
            + self.ids.keys().map(|text| text.len()).sum::<usize>()
    }
}

/// One carry unit, 2^1022. Partials stay below it, so a two-sum of two
/// partials stays below 2^1024 and never overflows.
const CARRY_UNIT: f64 = f64::from_bits(0x7FD0_0000_0000_0000);
/// A sum of numbers past this many carry units is past the number range:
/// the partials add less than one unit, and 4 units are 2^1024.
const MAX_FINITE_CARRY: u64 = 4;
/// Sums of whole numbers keep one partial and short sums of decimal
/// fractions two, so they need no heap block; long fractional sums spill.
const INLINE_PARTIALS: usize = 2;

/// The exact sum of finite numbers, which adds and removes them in any order
/// and rounds once when read: Shewchuk's nonoverlapping partials, as in
/// Python's `math.fsum`. A removal subtracts exactly, so after any edits the
/// sum is bit for bit the sum of a fresh build.
///
/// `PIVOTBY` rounds after each row instead. That result depends on the row
/// order, which an incremental cache cannot replay once it removes a row,
/// so the two sums can differ; the pivot's is the correctly rounded one.
#[derive(Default)]
struct ExactSum {
    /// Nonzero partials in increasing magnitude, then zeros. Unused while
    /// `spilled` holds the sum.
    inline: [f64; INLINE_PARTIALS],
    spilled: Option<Box<SpilledSum>>,
}

/// A sum with more partials than fit inline, or past one carry unit.
struct SpilledSum {
    partials: Vec<f64>,
    /// Signed carry units that the partials do not hold.
    carry: i64,
}

/// `partials` as the inline form: padded with zeros.
fn inline_partials(partials: &[f64]) -> [f64; INLINE_PARTIALS] {
    let mut inline = [0.0; INLINE_PARTIALS];
    inline[..partials.len()].copy_from_slice(partials);
    inline
}

impl ExactSum {
    // Inline at both callers (a row update and a build's merge), for the
    // reason given on `Partial::update`.
    #[inline(always)]
    fn add(&mut self, number: f64) {
        // Sums of whole numbers keep one partial and add without a rounding
        // error, so they skip the general path.
        if self.spilled.is_none() && self.inline[1] == 0.0 {
            let (sum, error) = two_sum(self.inline[0], number);
            if error == 0.0 && sum.abs() < CARRY_UNIT {
                self.inline[0] = sum;
                return;
            }
        }

        if let Some(spilled) = &mut self.spilled {
            let SpilledSum { partials, carry } = &mut **spilled;
            let start_count = partials.len();
            partials.push(0.0);
            let count = grow_partials(partials, start_count, number, carry);
            partials.truncate(count);

            // Release the heap block once the sum fits inline again.
            if *carry == 0 && count <= INLINE_PARTIALS {
                self.inline = inline_partials(partials);
                self.spilled = None;
            }
            return;
        }

        // One spare slot for the partial that the addition may add.
        let mut partials = [0.0; INLINE_PARTIALS + 1];
        partials[..INLINE_PARTIALS].copy_from_slice(&self.inline);
        let mut carry = 0;
        let count = grow_partials(&mut partials, self.inline_count(), number, &mut carry);
        if carry == 0 && count <= INLINE_PARTIALS {
            self.inline = inline_partials(&partials[..count]);
        } else {
            self.spilled = Some(Box::new(SpilledSum {
                partials: partials[..count].to_vec(),
                carry,
            }));
        }
    }

    /// Adds the exact sum `other` holds, so the result equals adding its
    /// numbers one by one.
    fn merge(&mut self, other: &Self) {
        let partials = match &other.spilled {
            Some(spilled) => spilled.partials.as_slice(),
            None => &other.inline[..other.inline_count()],
        };
        for &partial in partials {
            self.add(partial);
        }
        let carry = other.spilled.as_ref().map_or(0, |spilled| spilled.carry);
        if carry != 0 {
            let inline = &self.inline;
            let target = self.spilled.get_or_insert_with(|| {
                let count = inline.iter().take_while(|&&partial| partial != 0.0).count();
                Box::new(SpilledSum {
                    partials: inline[..count].to_vec(),
                    carry: 0,
                })
            });
            target.carry += carry;
        }
    }

    fn inline_count(&self) -> usize {
        self.inline
            .iter()
            .take_while(|&&partial| partial != 0.0)
            .count()
    }

    /// The sum rounded once to the nearest number, ties to even. A sum past
    /// the number range is infinite, which shows `#NUM!`, as a `PIVOTBY`
    /// sum that overflows does.
    fn value(&self) -> f64 {
        let Some(spilled) = &self.spilled else {
            return round_partials(&self.inline[..self.inline_count()]);
        };
        if spilled.carry == 0 {
            return round_partials(&spilled.partials);
        }
        if spilled.carry.unsigned_abs() > MAX_FINITE_CARRY {
            return f64::INFINITY.copysign(spilled.carry as f64);
        }

        // Add the carry back one unit at a time. The running sum moves
        // monotonically from the partials to the result, so no step
        // overflows unless the result does. The copy is rare: only a sum
        // past one carry unit (2^1022) reads this path, and only numbers near
        // the overflow limit reach it.
        let unit = CARRY_UNIT.copysign(spilled.carry as f64);
        let mut partials = spilled.partials.clone();
        for _ in 0..spilled.carry.unsigned_abs() {
            let start_count = partials.len();
            let (count, high) = two_sum_partials(&mut partials, start_count, unit);
            if !high.is_finite() {
                return f64::INFINITY.copysign(unit);
            }
            partials.truncate(count);
            if high != 0.0 {
                partials.push(high);
            }
        }
        round_partials(&partials)
    }

    fn retained_bytes(&self) -> usize {
        self.spilled.as_ref().map_or(0, |spilled| {
            size_of::<SpilledSum>() + spilled.partials.capacity() * size_of::<f64>()
        })
    }
}

/// Adds `number` exactly to the first `start_count` partials, and moves whole
/// carry units into `carry`. Returns the new partial count, at most
/// `start_count + 1`, so `partials` needs one spare slot.
fn grow_partials(partials: &mut [f64], start_count: usize, number: f64, carry: &mut i64) -> usize {
    let mut count = start_count;
    let mut addend = number;
    loop {
        *carry += take_carry_units(&mut addend);
        let (kept, high) = two_sum_partials(partials, count, addend);
        count = kept;
        if high.abs() < CARRY_UNIT {
            if high != 0.0 {
                partials[count] = high;
                count += 1;
            }
            return count;
        }

        // The top partial reached a carry unit. Move the units out and add
        // the rest to the lower partials again, so the partials stay
        // nonoverlapping and below one unit.
        addend = high;
    }
}

/// Moves the whole carry units out of `number` and returns their signed
/// count. Each subtraction is exact: the unit is a multiple of the ulp of
/// `number`, and the difference is smaller than `number`.
#[allow(
    clippy::while_float,
    reason = "each step takes one whole unit off `number` exactly, so its size falls below the unit"
)]
fn take_carry_units(number: &mut f64) -> i64 {
    let mut units = 0;
    while number.abs() >= CARRY_UNIT {
        let unit = CARRY_UNIT.copysign(*number);
        *number -= unit;
        units += if unit > 0.0 { 1 } else { -1 };
    }
    units
}

/// `a + b` rounded, and its exact rounding error (Knuth's two-sum, which
/// needs no magnitude order).
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    let b_rounded = sum - a;
    let a_rounded = sum - b_rounded;
    (sum, (a - a_rounded) + (b - b_rounded))
}

/// Adds `addend` to the first `count` partials with error-free two-sums.
/// The nonzero rounding errors replace the partials in increasing
/// magnitude; returns their count and the rounded top, which is not stored.
fn two_sum_partials(partials: &mut [f64], count: usize, addend: f64) -> (usize, f64) {
    let mut high = addend;
    let mut kept = 0;
    for index in 0..count {
        let (sum, error) = two_sum(high, partials[index]);
        if error != 0.0 {
            partials[kept] = error;
            kept += 1;
        }
        high = sum;
    }
    (kept, high)
}

/// Rounds the exact sum of nonoverlapping `partials` in increasing
/// magnitude once, ties to even, as Python's `math.fsum` does.
fn round_partials(partials: &[f64]) -> f64 {
    let Some((&top, lower)) = partials.split_last() else {
        return 0.0;
    };
    let mut high = top;
    let mut low = 0.0;
    let mut remaining = lower.len();
    while remaining > 0 {
        remaining -= 1;
        let previous = high;
        high = previous + lower[remaining];
        low = lower[remaining] - (high - previous);
        if low != 0.0 {
            break;
        }
    }

    // `high + low` is exact, so `low` is half an ulp at most. When it is
    // exactly half an ulp and the next partial has the same sign, the
    // exact sum lies past the tie: round away from `high`.
    if remaining > 0
        && ((low < 0.0 && lower[remaining - 1] < 0.0) || (low > 0.0 && lower[remaining - 1] > 0.0))
    {
        let doubled = low * 2.0;
        let rounded = high + doubled;
        if doubled == rounded - high {
            high = rounded;
        }
    }
    high
}

/// The partial aggregate of one value field over one pair of groups.
#[derive(Default)]
struct Partial {
    /// The numbers' exact sum, for SUM and AVERAGE only.
    sum: ExactSum,
    numbers: u32,
    nonblank: u32,
    /// Error rows by source row: the first one is the aggregate's error.
    #[allow(
        clippy::box_collection,
        reason = "Error-free partials retain one pointer, not an inline tree header"
    )]
    #[expect(
        clippy::type_complexity,
        reason = "an optional boxed map, boxed for the reason above; a named wrapper would add nothing"
    )]
    errors: Option<Box<BTreeMap<u32, FormulaError>>>,
    /// `(tag, key) → rows` for MIN, MAX and DISTINCTCOUNT.
    #[allow(
        clippy::box_collection,
        reason = "SUM/COUNT/AVERAGE partials retain one pointer, not an unused tree header"
    )]
    #[expect(
        clippy::type_complexity,
        reason = "an optional boxed map, boxed for the reason above; a named wrapper would add nothing"
    )]
    multiset: Option<Box<BTreeMap<(u8, u64), u32>>>,
}

/// Number bits that sort like the numbers: flip negatives, set the sign bit
/// of positives. Negative zero folds into zero.
fn ordered_bits(number: f64) -> u64 {
    let bits = (number + 0.0).to_bits();
    if bits >> 63 == 1 {
        !bits
    } else {
        bits | (1 << 63)
    }
}

const fn number_from_ordered_bits(bits: u64) -> f64 {
    f64::from_bits(if bits >> 63 == 1 {
        bits & !(1 << 63)
    } else {
        !bits
    })
}

/// `number`, or `#NUM!` when an aggregate overflowed, as the worksheet
/// functions report it.
const fn finite_number(number: f64) -> Value {
    if number.is_finite() {
        Value::number(number)
    } else {
        Value::Error(FormulaError::Num)
    }
}

impl Partial {
    // Inline at each caller: a row added or removed, and a value replaced
    // in place. With more than one caller wasm-opt keeps it out of line,
    // and every edit then pays a call per aggregate.
    #[inline(always)]
    fn update(
        &mut self,
        aggregation: Aggregation,
        (kind, payload): (u8, u64),
        row: u32,
        adding: bool,
    ) {
        if kind != CONTRIBUTION_BLANK {
            if adding {
                self.nonblank += 1;
            } else {
                self.nonblank -= 1;
            }
        }

        let multiset_key = match kind {
            CONTRIBUTION_NUMBER => {
                let number = f64::from_bits(payload);
                if aggregation.keeps_sum() {
                    self.sum.add(if adding { number } else { -number });
                }
                if adding {
                    self.numbers += 1;
                } else {
                    self.numbers -= 1;
                }
                Some((TAG_NUMBER, ordered_bits(number)))
            }
            CONTRIBUTION_TEXT if aggregation == Aggregation::DistinctCount => {
                Some((TAG_TEXT, payload))
            }
            CONTRIBUTION_BOOL if aggregation == Aggregation::DistinctCount => {
                Some((TAG_BOOL, payload))
            }
            CONTRIBUTION_ERROR if aggregation.shows_errors() => {
                let error = FormulaError::from_slot(payload).unwrap_or(FormulaError::Value);
                if adding {
                    self.errors.get_or_insert_default().insert(row, error);
                } else if let Some(errors) = &mut self.errors {
                    errors.remove(&row);
                    if errors.is_empty() {
                        self.errors = None;
                    }
                }
                None
            }
            _ => None,
        };

        if let Some(key) = multiset_key.filter(|_| aggregation.keeps_multiset()) {
            let multiset = self.multiset.get_or_insert_default();
            if adding {
                *multiset.entry(key).or_insert(0) += 1;
            } else if let Some(count) = multiset.get_mut(&key) {
                *count -= 1;
                if *count == 0 {
                    multiset.remove(&key);
                    if multiset.is_empty() {
                        self.multiset = None;
                    }
                }
            }
        }
    }

    /// Adds the rows `other` aggregates, as if each had been added here.
    fn merge(&mut self, other: &Self) {
        self.sum.merge(&other.sum);
        self.numbers += other.numbers;
        self.nonblank += other.nonblank;
        if let Some(errors) = &other.errors {
            self.errors
                .get_or_insert_default()
                .extend(errors.iter().map(|(&row, &error)| (row, error)));
        }
        if let Some(multiset) = &other.multiset {
            let target = self.multiset.get_or_insert_default();
            for (&key, &count) in multiset.iter() {
                *target.entry(key).or_insert(0) += count;
            }
        }
    }

    fn result(&self, aggregation: Aggregation) -> Value {
        if aggregation.shows_errors() {
            if let Some((_, &error)) = self
                .errors
                .as_ref()
                .and_then(|errors| errors.first_key_value())
            {
                return Value::Error(error);
            }
        }

        let numbers = || {
            self.multiset
                .as_ref()
                .map(|multiset| multiset.range((TAG_NUMBER, 0)..=(TAG_NUMBER, u64::MAX)))
        };
        match aggregation {
            Aggregation::Sum => Value::number(self.sum.value()),
            Aggregation::Count => Value::number(f64::from(self.numbers)),
            Aggregation::Average if self.numbers == 0 => Value::Error(FormulaError::DivZero),
            Aggregation::Average => Value::number(self.sum.value() / f64::from(self.numbers)),
            Aggregation::Min => Value::number(
                numbers()
                    .and_then(|mut keys| keys.next())
                    .map_or(0.0, |(&(_, bits), _)| number_from_ordered_bits(bits)),
            ),
            Aggregation::Max => Value::number(
                numbers()
                    .and_then(|mut keys| keys.next_back())
                    .map_or(0.0, |(&(_, bits), _)| number_from_ordered_bits(bits)),
            ),
            Aggregation::CountA => Value::number(f64::from(self.nonblank)),
            Aggregation::DistinctCount => {
                Value::number(self.multiset.as_ref().map_or(0, |multiset| multiset.len()) as f64)
            }
            Aggregation::Product => self.product(),
            Aggregation::StdDev | Aggregation::StdDevP | Aggregation::Var | Aggregation::VarP => {
                self.deviation(aggregation)
            }
        }
    }

    /// PRODUCT of the numbers: 0 without numbers, as the worksheet
    /// function's. The walk stops at a zero factor or once the product
    /// overflows, so a large group costs a few dozen factors, not one per
    /// distinct number.
    #[cold]
    #[inline(never)]
    fn product(&self) -> Value {
        let Some(multiset) = self.multiset.as_ref().filter(|_| self.numbers > 0) else {
            return Value::number(0.0);
        };
        if multiset.contains_key(&(TAG_NUMBER, ordered_bits(0.0))) {
            return Value::number(0.0);
        }
        let mut product = 1.0;
        for (&(_, bits), &count) in multiset.range((TAG_NUMBER, 0)..=(TAG_NUMBER, u64::MAX)) {
            product *=
                number_from_ordered_bits(bits).powi(i32::try_from(count).unwrap_or(i32::MAX));
            if !product.is_finite() || product == 0.0 {
                break;
            }
        }
        finite_number(product)
    }

    /// VAR, VARP, STDEV or STDEVP of the numbers: `#DIV/0!` without two
    /// numbers (one for the population forms). The mean comes from the
    /// exact sum the partial keeps, so one pass over the distinct numbers
    /// sums the squared deviations, as the worksheet functions do.
    #[cold]
    #[inline(never)]
    fn deviation(&self, aggregation: Aggregation) -> Value {
        let population = matches!(aggregation, Aggregation::StdDevP | Aggregation::VarP);
        let count = f64::from(self.numbers);
        let divisor = if population { count } else { count - 1.0 };
        let Some(multiset) = self.multiset.as_ref().filter(|_| divisor > 0.0) else {
            return Value::Error(FormulaError::DivZero);
        };
        let mean = self.sum.value() / count;
        let squares: f64 = multiset
            .range((TAG_NUMBER, 0)..=(TAG_NUMBER, u64::MAX))
            .map(|(&(_, bits), &count)| {
                let deviation = number_from_ordered_bits(bits) - mean;
                deviation * deviation * f64::from(count)
            })
            .sum();
        let variance = squares / divisor;
        finite_number(
            if matches!(aggregation, Aggregation::Var | Aggregation::VarP) {
                variance
            } else {
                variance.sqrt()
            },
        )
    }

    fn retained_bytes(&self) -> usize {
        // A B-tree entry costs its key and value plus a share of the node.
        const BTREE_ENTRY_OVERHEAD: usize = 8;
        self.sum.retained_bytes()
            + self.errors.as_ref().map_or(0, |errors| {
                size_of::<BTreeMap<u32, FormulaError>>()
                    + errors.len()
                        * (size_of::<u32>() + size_of::<FormulaError>() + BTREE_ENTRY_OVERHEAD)
            })
            + self.multiset.as_ref().map_or(0, |multiset| {
                size_of::<BTreeMap<(u8, u64), u32>>()
                    + multiset.len()
                        * (size_of::<(u8, u64)>() + size_of::<u32>() + BTREE_ENTRY_OVERHEAD)
            })
    }
}

/// How an axis orders the items of each level: by key in each level's
/// direction, or by value on the levels `sort` names.
struct AxisOrder<'a> {
    descending: &'a [bool],
    /// The axis's fields, outermost first, which `manual` names.
    fields: &'a [usize],
    /// Manual item orders; a level sorted by value ignores its own.
    manual: &'a [ItemOrder],
    sort: &'a ValueOrder,
}

impl AxisOrder<'_> {
    /// The order of sibling groups `left` and `right`.
    fn compare(
        &self,
        left: u32,
        right: u32,
        left_group: &AxisGroup,
        right_group: &AxisGroup,
    ) -> std::cmp::Ordering {
        let level = left_group.depth as usize - 1;
        let labels = compare_group_values(&left_group.label, &right_group.label);
        if let Some(descending) = self.sort.levels.get(level).copied().flatten() {
            let value = |group: u32| {
                self.sort
                    .values
                    .get(group as usize)
                    .unwrap_or(&Value::Blank)
            };
            return compare_by_value(value(left), value(right), descending).then(labels);
        }
        let manual = self
            .fields
            .get(level)
            .and_then(|field| self.manual.iter().find(|order| order.field == *field));
        if let Some(order) = manual {
            let rank = order
                .rank(&left_group.label)
                .cmp(&order.rank(&right_group.label));
            return rank.then(labels);
        }
        if self.descending.get(level).copied().unwrap_or(false) {
            labels.reverse()
        } else {
            labels
        }
    }
}

/// The levels of an axis sorted by value, with their direction, and the
/// sort value of each group of those levels, by group id.
#[derive(Default)]
struct ValueOrder {
    levels: Vec<Option<bool>>,
    values: Vec<Value>,
}

/// The item `key` of `field` as the output shows it: a grouped field's item
/// text (`Jan`, `0-9`), any other key as it is. Grouped field `g` is field
/// `source_width + g`.
fn item_label(groups: &[FieldGroup], source_width: usize, field: usize, key: Value) -> Value {
    match field
        .checked_sub(source_width)
        .and_then(|index| groups.get(index))
    {
        Some(group) => group.label(&key),
        None => key,
    }
}

/// Whether two names are equal without case. Text that is all ASCII
/// compares in place, without allocation; other text compares lower-cased.
fn same_name(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() {
        left.eq_ignore_ascii_case(right)
    } else {
        left.to_lowercase() == right.to_lowercase()
    }
}

/// [`field_name`], borrowing a text header instead of copying it.
fn field_name_ref(header: &Value, field: usize) -> Cow<'_, str> {
    if let Value::Text(text) = header {
        if !text.is_empty() {
            return Cow::Borrowed(text);
        }
    }
    Cow::Owned(field_name(header, field))
}

/// The name of a source field: its header, or `ColumnN` for a blank header.
pub(crate) fn field_name(header: &Value, field: usize) -> String {
    match header {
        Value::Text(text) if !text.is_empty() => text.to_string(),
        Value::Number(number) => NumberText::of(*number).as_str().to_owned(),
        Value::Bool(true) => "TRUE".into(),
        Value::Bool(false) => "FALSE".into(),
        Value::Text(_) | Value::Blank | Value::Error(_) => format!("Column{}", field + 1),
    }
}

/// The source fields of a pivot, for the field list: each field's name and
/// type, and the date parts Excel's automatic grouping gives it as a date
/// field (bit `n` for [`crate::pivot_grouping::DatePart`] code `n`; 0 for a field that holds
/// anything but numbers).
pub(crate) struct SourceFields {
    pub(crate) names: Vec<String>,
    pub(crate) types: Vec<u8>,
    pub(crate) date_groups: Vec<u8>,
}

/// The name, type and automatic date groups of every source field.
pub(crate) fn source_fields(source: &impl PivotSource) -> SourceFields {
    let width = source.width();
    let names = (0..width)
        .map(|field| field_name(&source.header(field), field))
        .collect();
    let (types, date_groups) = (0..width).map(|field| field_type(source, field)).unzip();
    SourceFields {
        names,
        types,
        date_groups,
    }
}

/// The type of `field`: the one type of every nonblank value, blank for an
/// empty field, or mixed; and for a number field, the bits of the date
/// parts [`automatic_date_parts`] gives its smallest and largest number.
fn field_type(source: &impl PivotSource, field: usize) -> (u8, u8) {
    let mut seen = FIELD_BLANK;
    let (mut smallest, mut largest) = (f64::INFINITY, f64::NEG_INFINITY);
    for row in 0..source.rows() {
        let kind = match source.value(row, field) {
            Value::Number(number) => {
                smallest = smallest.min(number);
                largest = largest.max(number);
                FIELD_NUMBER
            }
            Value::Text(text) if !text.is_empty() => FIELD_TEXT,
            Value::Bool(_) => FIELD_BOOL,
            Value::Text(_) | Value::Blank | Value::Error(_) => continue,
        };
        if seen == FIELD_BLANK {
            seen = kind;
        } else if seen != kind {
            return (FIELD_MIXED, 0);
        }
    }
    if seen != FIELD_NUMBER {
        return (seen, 0);
    }
    let parts = automatic_date_parts(smallest, largest);
    let bits = parts.iter().fold(0, |bits, part| bits | 1 << part.code());
    (seen, bits)
}

/// The incremental grouping and aggregates of one pivot table over its
/// source rows. An edit of k rows costs partial updates in proportion to k,
/// not to the source size (see the module docs). The output cells are read
/// from it on demand.
pub(crate) struct PivotCache {
    definition: PivotDefinition,
    headers: Vec<Value>,
    row_axis: Axis,
    col_axis: Axis,
    /// Value fields in output order, measures included. `definition.values`
    /// holds only the aggregated ones, so the row loops never skip a slot.
    outputs: Vec<PivotValue>,
    /// Leaf group of each source row on each axis, or `NO_GROUP`.
    row_leaf: Vec<u32>,
    col_leaf: Vec<u32>,
    /// What each source row contributed to each value field, row-major.
    contribution_kinds: Vec<u8>,
    contribution_payloads: Vec<u64>,
    /// Rows whose key field holds an error; the first one is the pivot's error.
    key_errors: BTreeMap<u32, FormulaError>,
    texts: TextIds,
    /// `(row group, col group) → slot`; slot `s` owns partials
    /// `s * values .. (s + 1) * values`.
    pairs: FxHashMap<u64, u32>,
    pair_rows: Vec<u32>,
    free_pairs: Vec<u32>,
    partials: Vec<Partial>,
    /// Pairs whose aggregates changed since the last [`Self::take_changes`].
    changed_pairs: Vec<(u32, u32)>,
    /// A group appeared or disappeared, a group label changed, or a header
    /// changed: the output needs a new layout.
    relayout: bool,
    /// Scratch buffers for one row's keys, group paths and text case fold,
    /// kept between rows so a row update does not allocate.
    keys: Vec<Value>,
    row_path: Vec<u32>,
    col_path: Vec<u32>,
    folded: String,
    /// Source rows a value filter leaves out, by row; empty without value
    /// filters. A value filter ranks aggregates, so a cache with one is
    /// built again for every source change instead of updated.
    value_filtered: Vec<bool>,
    /// Whether the definition has keep-lists, date ranges or label filters;
    /// without them the filter test passes every row at once.
    has_row_filters: bool,
    /// The grouped fields, bound to the source the cache was built from:
    /// field `source_width + g` reads grouping `g`.
    groups: Rc<[FieldGroup]>,
    /// The source's own field count.
    source_width: usize,
    /// Where each output slot's aggregate is in `definition.values`; `None`
    /// for a measure or a calculated field.
    aggregated: Vec<Option<u32>>,
    /// Each calculated field's formula, `None` when it does not parse.
    formulas: Vec<Option<ParsedField>>,
    /// The report filters: filters on fields off both axes, as indices
    /// into the definition's filters, in page order.
    pages: Vec<usize>,
    /// Per report filter, the source rows it leaves out; with none it shows
    /// "(All)".
    page_misses: Vec<u32>,
    /// The report filters each source row fails, as bits, `page_words`
    /// words per row; empty without report filters.
    page_bits: Vec<u64>,
    /// The value filters' unfiltered twin and the groups they hide; `None`
    /// without value filters.
    ranking: Option<Box<Ranking>>,
    #[cfg(test)]
    pub(crate) aggregate_updates: usize,
    #[cfg(test)]
    pub(crate) output_reads: std::cell::Cell<usize>,
}

/// A calculated field's parsed formula and, for each operand, the slot in
/// `definition.values` that sums the operand's field.
struct ParsedField {
    formula: CalcFormula,
    sums: Vec<u32>,
}

/// The aggregates a cache keeps: each plain value field's, then a SUM of
/// each field a calculated field reads, as Excel evaluates calculated
/// fields on sums.
struct ValuePlan {
    values: Vec<PivotValue>,
    aggregated: Vec<Option<u32>>,
    formulas: Vec<Option<ParsedField>>,
}

impl ValuePlan {
    /// The plan of `definition`'s value fields. Calculated fields resolve
    /// names against the source `headers` without case; a formula that does
    /// not parse has no plan, and its cells show `#NAME?`.
    fn new(definition: &PivotDefinition, headers: &[Value]) -> Self {
        let mut values: Vec<PivotValue> = Vec::new();
        let first_calculated = headers.len() + definition.groups.len();
        let aggregated = definition
            .values
            .iter()
            .map(|value| {
                (value.measure.is_none() && value.calculated(first_calculated).is_none()).then(
                    || {
                        values.push(value.clone());
                        (values.len() - 1) as u32
                    },
                )
            })
            .collect();
        let mut resolve = |name: &str| {
            (0..headers.len())
                .find(|&field| same_name(&field_name_ref(&headers[field], field), name))
        };
        let formulas = definition
            .calculated
            .iter()
            .map(|field| {
                let formula = CalcFormula::parse(&field.formula, &mut resolve).ok()?;
                let sums = formula
                    .operands()
                    .iter()
                    .map(|&operand| sum_slot(&mut values, operand))
                    .collect();
                Some(ParsedField { formula, sums })
            })
            .collect();
        Self {
            values,
            aggregated,
            formulas,
        }
    }
}

/// The slot in `values` that sums `field`, added when none does.
fn sum_slot(values: &mut Vec<PivotValue>, field: usize) -> u32 {
    let found = values
        .iter()
        .position(|value| value.field == field && value.aggregation == Aggregation::Sum);
    let slot = found.unwrap_or_else(|| {
        values.push(PivotValue {
            field,
            aggregation: Aggregation::Sum,
            name: None,
            measure: None,
            show_as: None,
        });
        values.len() - 1
    });
    slot as u32
}

/// The groups of each axis that value filters hide, by group id.
#[derive(PartialEq, Eq)]
struct HiddenGroups {
    rows: Vec<bool>,
    columns: Vec<bool>,
}

/// What a value-filtered cache keeps to re-rank its items on an edit: a
/// twin built without the value filters, which aggregates every item, and
/// the groups the filters hid at the last ranking.
struct Ranking {
    twin: PivotCache,
    hidden: HiddenGroups,
}

/// For one axis depth: the groups there that the layout shows, by dense id,
/// and for each leaf group the dense id of its ancestor there (`NO_GROUP`
/// when hidden or not a leaf).
struct ShownAncestors {
    groups: Vec<u32>,
    leaf_ids: Vec<u32>,
}

impl ShownAncestors {
    fn new(axis: &Axis, depth: u32, shown: impl Fn(u32) -> bool) -> Self {
        let mut ids = vec![NO_GROUP; axis.groups.len()];
        let mut groups = Vec::new();
        for (index, entry) in axis.groups.iter().enumerate() {
            let group = index as u32;
            let live = entry.rows > 0 || group == ROOT;
            if entry.depth == depth && live && shown(group) {
                ids[group as usize] = groups.len() as u32;
                groups.push(group);
            }
        }
        let leaf_ids = axis
            .groups
            .iter()
            .enumerate()
            .map(|(group, entry)| {
                if entry.depth as usize == axis.width && entry.rows > 0 {
                    ids[axis.ancestor(group as u32, depth) as usize]
                } else {
                    NO_GROUP
                }
            })
            .collect();
        Self { groups, leaf_ids }
    }
}

/// Buffers of one counting pass over the base rows for one pair of depths.
struct CellScratch {
    /// Start of each cell's rows in `order`; `starts[cell + 1]` first holds
    /// the cell's row count.
    starts: Vec<u32>,
    /// Next free slot of each cell while rows are placed.
    next: Vec<u32>,
    /// The cell of each base row, or `NO_GROUP`.
    cell_of_row: Vec<u32>,
    /// Base rows grouped by cell.
    order: Vec<u32>,
    /// Also visit cells with no base rows, for measures over other tables.
    include_empty: bool,
}

impl CellScratch {
    fn new(cells: usize, rows: usize, include_empty: bool) -> Self {
        Self {
            starts: vec![0; cells + 1],
            next: Vec::with_capacity(cells + 1),
            cell_of_row: vec![NO_GROUP; rows],
            order: vec![0; rows],
            include_empty,
        }
    }
}

/// One measure value cell of a pivot output and its filter context.
pub(crate) struct MeasureCell<'a> {
    /// Row-major offset of the cell in the output.
    pub(crate) offset: usize,
    /// Value-field slot of the measure.
    pub(crate) slot: usize,
    /// Base rows of the cell, ascending.
    pub(crate) rows: &'a [u32],
    /// The row and column groups of the cell.
    pub(crate) groups: (u32, u32),
}

/// The callback that evaluates each measure cell of a pivot output.
pub(crate) type MeasureVisit<'v> = dyn FnMut(&MeasureCell<'_>) + 'v;

/// The base rows of a pivot grouped by their row-axis and column-axis
/// ancestors at one pair of depths: the rows of each group pair the cache
/// already has, found by two counting passes over the rows, without hashing
/// or comparing keys. A measure's `CALCULATE` that removes every axis level
/// below those depths reads them (see `store::measures`).
pub(crate) struct AncestorRows {
    depths: (u32, u32),
    /// Dense id of each row-axis group at `depths.0`, or `NO_GROUP`.
    row_ids: Vec<u32>,
    /// Dense id of each column-axis group at `depths.1`, or `NO_GROUP`.
    col_ids: Vec<u32>,
    /// The runs of row id `r` are `row_runs[r]..row_runs[r + 1]`.
    row_runs: Vec<u32>,
    /// The column id of each run, ascending within one row id.
    run_cols: Vec<u32>,
    /// The start of each run in `order`, then the end of the last.
    run_starts: Vec<u32>,
    /// Base rows ordered by row id, then column id, then row.
    order: Vec<u32>,
}

impl AncestorRows {
    pub(crate) const fn depths(&self) -> (u32, u32) {
        self.depths
    }

    /// The run of the ancestors of `groups`, whose depths are at least
    /// [`AncestorRows::depths`]; `None` when that pair has no rows.
    pub(crate) fn run(&self, cache: &PivotCache, groups: (u32, u32)) -> Option<usize> {
        let row = self.row_ids[cache.row_axis.ancestor(groups.0, self.depths.0) as usize];
        let col = self.col_ids[cache.col_axis.ancestor(groups.1, self.depths.1) as usize];
        let first = *self.row_runs.get(row as usize)? as usize;
        let end = *self.row_runs.get(row as usize + 1)? as usize;
        let offset = self.run_cols[first..end].binary_search(&col).ok()?;
        Some(first + offset)
    }

    /// The base rows of run `run`, ascending.
    pub(crate) fn rows(&self, run: usize) -> &[u32] {
        &self.order[self.run_starts[run] as usize..self.run_starts[run + 1] as usize]
    }
}

/// For the groups of one axis at one depth: the dense id of each group at
/// that depth with rows (`NO_GROUP` for others), the dense id of each leaf
/// group's ancestor there, and how many ids there are.
type DenseAncestors = (Vec<u32>, Vec<u32>, usize);

fn dense_ancestors(axis: &Axis, depth: u32) -> DenseAncestors {
    let mut ids = vec![NO_GROUP; axis.groups.len()];
    let mut count = 0;
    for (id, group) in ids.iter_mut().zip(&axis.groups) {
        if group.depth == depth && group.rows > 0 {
            *id = count;
            count += 1;
        }
    }
    let leaves = axis
        .groups
        .iter()
        .enumerate()
        .map(|(group, entry)| {
            if entry.depth as usize == axis.width && entry.rows > 0 {
                ids[axis.ancestor(group as u32, depth) as usize]
            } else {
                NO_GROUP
            }
        })
        .collect();
    (ids, leaves, count as usize)
}

/// Orders `rows` stably by `key_of[row]`. Every key is below `keys`.
fn counting_sort(rows: &[u32], keys: usize, key_of: &[u32]) -> Vec<u32> {
    let key = |row: u32| key_of[row as usize];
    let mut starts = vec![0u32; keys + 1];
    for &row in rows {
        starts[key(row) as usize + 1] += 1;
    }
    for index in 1..starts.len() {
        starts[index] += starts[index - 1];
    }
    let mut sorted = vec![0; rows.len()];
    for &row in rows {
        let slot = &mut starts[key(row) as usize];
        sorted[*slot as usize] = row;
        *slot += 1;
    }
    sorted
}

fn pair_key(row_group: u32, col_group: u32) -> u64 {
    (u64::from(row_group) << 32) | u64::from(col_group)
}

/// The row and column group of a [`pair_key`].
const fn pair_groups(key: u64) -> (u32, u32) {
    ((key >> 32) as u32, key as u32)
}

/// A pair of groups and the slot of its aggregates, while a build rolls
/// them up.
struct SlotPair {
    row_group: u32,
    col_group: u32,
    slot: u32,
}

/// What [`PivotCache::update_values`] did with a row.
enum RowUpdate {
    /// The row kept its groups and its new values replaced the old ones.
    InPlace,
    /// A key moved the row; its keys, free of errors, are in `keys`, read
    /// after the filters passed.
    KeysRead,
    /// The row was not grouped, a filter now drops it, a key holds an error,
    /// or the pivot has more than [`IN_PLACE_VALUES`] value fields; the
    /// caller reads the row again.
    Skipped,
}

/// The kind and payload `value` contributes to a value field aggregated by
/// `aggregation`. DISTINCTCOUNT text takes a reference to the id of its
/// case fold, which the row releases when it stops contributing it.
fn contribution(
    aggregation: Aggregation,
    value: Value,
    folded: &mut String,
    texts: &mut TextIds,
) -> (u8, u64) {
    match value {
        Value::Blank => (CONTRIBUTION_BLANK, 0),
        number @ Value::Number(_) => match range_number(&number) {
            Ok(Some(finite)) => (CONTRIBUTION_NUMBER, finite.to_bits()),
            Ok(None) => (CONTRIBUTION_BLANK, 0),
            Err(error) => (CONTRIBUTION_ERROR, error.slot() as u64),
        },
        Value::Text(text) => (
            CONTRIBUTION_TEXT,
            if aggregation == Aggregation::DistinctCount {
                fold_case(&text, folded);
                u64::from(texts.acquire(folded))
            } else {
                0
            },
        ),
        Value::Bool(boolean) => (CONTRIBUTION_BOOL, u64::from(boolean)),
        Value::Error(error) => (CONTRIBUTION_ERROR, error.slot() as u64),
    }
}

impl PivotCache {
    /// Value definitions in output order.
    pub(crate) fn values(&self) -> &[PivotValue] {
        &self.outputs
    }

    /// Gives each measure value without a custom caption its measure's name,
    /// as Excel heads a measure column with the measure name.
    pub(crate) fn name_measures(&mut self, mut name_of: impl FnMut(&str) -> Option<String>) {
        for value in &mut self.outputs {
            if value.name.is_none() {
                value.name = value.measure.as_deref().and_then(&mut name_of);
            }
        }
    }

    /// The definition the cache was built from, without measure values.
    pub(crate) const fn definition(&self) -> &PivotDefinition {
        &self.definition
    }

    /// Depth of a row (`on_rows`) or column group: 0 for the grand total.
    pub(crate) fn group_depth(&self, on_rows: bool, group: u32) -> usize {
        self.axis(on_rows).groups[group as usize].depth as usize
    }

    /// The base rows grouped by their ancestors at `depths`; see
    /// [`AncestorRows`].
    #[inline(never)]
    pub(crate) fn ancestor_rows(&self, depths: (u32, u32)) -> AncestorRows {
        let (row_ids, row_leaves, row_count) = dense_ancestors(&self.row_axis, depths.0);
        let (col_ids, col_leaves, col_count) = dense_ancestors(&self.col_axis, depths.1);
        // The dense ancestor ids of each grouped base row.
        let mut row_of = vec![NO_GROUP; self.row_leaf.len()];
        let mut col_of = vec![NO_GROUP; self.row_leaf.len()];
        let mut grouped = Vec::with_capacity(self.row_leaf.len());
        for (row, (&row_leaf, &col_leaf)) in self.row_leaf.iter().zip(&self.col_leaf).enumerate() {
            if row_leaf == NO_GROUP || col_leaf == NO_GROUP {
                continue;
            }
            let (row_id, col_id) = (row_leaves[row_leaf as usize], col_leaves[col_leaf as usize]);
            if row_id != NO_GROUP && col_id != NO_GROUP {
                row_of[row] = row_id;
                col_of[row] = col_id;
                grouped.push(row as u32);
            }
        }
        // Column ids first, then a stable pass by row id: each pair's rows
        // are one run, in row order.
        let by_col = counting_sort(&grouped, col_count, &col_of);
        let order = counting_sort(&by_col, row_count, &row_of);

        let mut row_runs = vec![0u32; row_count + 1];
        let mut run_cols = Vec::new();
        let mut run_starts = Vec::new();
        let mut previous = None;
        for (position, &row) in order.iter().enumerate() {
            let pair = (row_of[row as usize], col_of[row as usize]);
            if previous != Some(pair) {
                previous = Some(pair);
                row_runs[pair.0 as usize + 1] += 1;
                run_cols.push(pair.1);
                run_starts.push(position as u32);
            }
        }
        run_starts.push(order.len() as u32);
        for index in 1..row_runs.len() {
            row_runs[index] += row_runs[index - 1];
        }
        AncestorRows {
            depths,
            row_ids,
            col_ids,
            row_runs,
            run_cols,
            run_starts,
            order,
        }
    }

    /// The label of a row or column group's ancestor at axis level `level`,
    /// for a level below the group's depth, as the output shows it. At the
    /// group's own depth the label is `Total`; past it, blank.
    pub(crate) fn path_label(&self, on_rows: bool, group: u32, level: usize) -> Value {
        let label = self.axis(on_rows).level_label(group, level);
        if level < self.group_depth(on_rows, group) {
            self.shown_label(on_rows, level, label)
        } else {
            label
        }
    }

    /// An item key of axis level `level` as the output shows it: a grouped
    /// field's item text, any other key as it is.
    fn shown_label(&self, on_rows: bool, level: usize, key: Value) -> Value {
        let fields = if on_rows {
            &self.definition.rows
        } else {
            &self.definition.columns
        };
        match fields.get(level) {
            Some(&field) => item_label(&self.groups, self.source_width, field, key),
            None => key,
        }
    }

    const fn axis(&self, on_rows: bool) -> &Axis {
        if on_rows {
            &self.row_axis
        } else {
            &self.col_axis
        }
    }

    /// Calls `evaluate` for every measure cell of `layout` with the base
    /// rows of that cell's filter context. For each pair of axis depths,
    /// every leaf group maps to the dense id of its ancestor at that depth
    /// that the layout shows, and one counting pass over the rows lists each
    /// cell's rows together. Cells with no base rows are visited only with
    /// `include_empty`.
    #[inline(never)]
    pub(crate) fn visit_measure_cells(
        &self,
        layout: &PivotLayout,
        include_empty: bool,
        evaluate: &mut MeasureVisit<'_>,
    ) {
        if layout.placeholder || !self.outputs.iter().any(|value| value.measure.is_some()) {
            return;
        }

        for row_depth in 0..=self.row_axis.width as u32 {
            let rows = ShownAncestors::new(&self.row_axis, row_depth, |group| {
                layout.shows_group(true, group)
            });
            for col_depth in 0..=self.col_axis.width as u32 {
                let cols = ShownAncestors::new(&self.col_axis, col_depth, |group| {
                    layout.shows_group(false, group)
                });
                // Both id lists hold groups the output shows, so the cell
                // index stays under the output cell bound and fits in `u32`.
                let width = cols.groups.len();
                let mut scratch = CellScratch::new(
                    rows.groups.len() * width,
                    self.row_leaf.len(),
                    include_empty,
                );
                for (row, cell) in scratch.cell_of_row.iter_mut().enumerate() {
                    let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
                    if row_leaf == NO_GROUP || col_leaf == NO_GROUP {
                        continue;
                    }
                    let (row_id, col_id) = (
                        rows.leaf_ids[row_leaf as usize],
                        cols.leaf_ids[col_leaf as usize],
                    );
                    if row_id != NO_GROUP && col_id != NO_GROUP {
                        *cell = row_id * width as u32 + col_id;
                        scratch.starts[*cell as usize + 1] += 1;
                    }
                }
                self.visit_cells(layout, &mut scratch, [&rows, &cols], evaluate);
            }
        }
    }

    /// Places each row under its cell (counts in `starts[cell + 1]`, rows
    /// stay ascending inside a cell) and evaluates every cell that has rows,
    /// and with `include_empty` every other one. Cell `c` pairs row group
    /// `axes[0].groups[c / width]` with column group `axes[1].groups[c % width]`.
    fn visit_cells(
        &self,
        layout: &PivotLayout,
        scratch: &mut CellScratch,
        axes: [&ShownAncestors; 2],
        evaluate: &mut MeasureVisit<'_>,
    ) {
        let CellScratch {
            starts,
            next,
            cell_of_row,
            order,
            include_empty,
        } = scratch;
        for index in 1..starts.len() {
            starts[index] += starts[index - 1];
        }
        next.clone_from(starts);
        for (row, &cell) in cell_of_row.iter().enumerate() {
            if cell != NO_GROUP {
                order[next[cell as usize] as usize] = row as u32;
                next[cell as usize] += 1;
            }
        }

        let width = axes[1].groups.len();
        for cell in 0..starts.len() - 1 {
            let rows = &order[starts[cell] as usize..starts[cell + 1] as usize];
            if rows.is_empty() && !*include_empty {
                continue;
            }
            let pair = (axes[0].groups[cell / width], axes[1].groups[cell % width]);
            for (slot, value) in self.outputs.iter().enumerate() {
                if value.measure.is_none() {
                    continue;
                }
                if let Some(offset) = layout.value_offset(pair.0, pair.1, slot) {
                    evaluate(&MeasureCell {
                        offset,
                        slot,
                        rows,
                        groups: pair,
                    });
                }
            }
        }
    }

    /// Groups and aggregates every source row. Fails with `#REF!` when a
    /// field is past the source width, and with `#NUM!` as soon as the groups
    /// pass [`MAX_PIVOT_GROUPS`], before memory grows further. Grouped
    /// fields read their base field through a [`GroupedSource`], with auto
    /// bounds read from this source. With value filters, an unfiltered twin
    /// ranks the items, and the cache leaves out
    /// the rows of the items they hide, so totals count only the items
    /// shown, as in Excel. The twin stays, so an edit re-ranks the items
    /// instead of building both again (see [`Self::update_rows`]).
    pub(crate) fn build(
        definition: &PivotDefinition,
        source: &impl PivotSource,
    ) -> Result<Self, FormulaError> {
        if definition
            .max_field()
            .is_some_and(|field| field >= source.width())
        {
            return Err(FormulaError::Ref);
        }
        let mut bound = definition.groups.clone();
        for group in &mut bound {
            group.bind(source);
        }
        let groups: Rc<[FieldGroup]> = bound.into();
        let resolved = definition.with_grouped_fields(source.width());
        // A pivot without grouped fields reads its source directly: the
        // wrapper's field check costs a few percent on every source read.
        if groups.is_empty() {
            return Self::build_filtered(&resolved, source, groups);
        }
        Self::build_filtered(
            &resolved,
            &GroupedSource::new(source, &groups),
            Rc::clone(&groups),
        )
    }

    /// [`Self::build`] of a `definition` resolved against `source`: with
    /// value filters, an unfiltered twin finds the rows they hide, and stays
    /// to rank the items again on an edit.
    fn build_filtered(
        definition: &PivotDefinition,
        source: &impl PivotSource,
        groups: Rc<[FieldGroup]>,
    ) -> Result<Self, FormulaError> {
        if definition.value_filters.is_empty() {
            return Self::build_leaving_out(definition, source, groups, Vec::new());
        }
        let mut unfiltered = definition.clone();
        unfiltered.value_filters.clear();
        // The twin only ranks: it shows no output, so no report filters.
        unfiltered.options.report_filter_rows = false;
        let twin = Self::build_leaving_out(&unfiltered, source, Rc::clone(&groups), Vec::new())?;
        let hidden = twin.hidden_groups(&definition.value_filters);
        let left_out = (0..twin.row_leaf.len())
            .map(|row| twin.left_out(row, &hidden))
            .collect();
        let mut cache = Self::build_leaving_out(definition, source, groups, left_out)?;
        cache.ranking = Some(Box::new(Ranking { twin, hidden }));
        Ok(cache)
    }

    /// [`Self::build`] of a definition with grouped fields numbered after
    /// the source's, read from `source` with `groups`, without the source
    /// rows marked in `value_filtered`.
    fn build_leaving_out(
        requested: &PivotDefinition,
        source: &impl PivotSource,
        groups: Rc<[FieldGroup]>,
        value_filtered: Vec<bool>,
    ) -> Result<Self, FormulaError> {
        let rows = source.rows();
        let source_width = source.width() - groups.len();
        let mut headers: Vec<Value> = (0..source.width())
            .map(|field| source.header(field))
            .collect();
        let plan = ValuePlan::new(requested, &headers[..source_width]);
        headers.extend(
            requested
                .calculated
                .iter()
                .map(|field| Value::text(field.name.as_str())),
        );
        let outputs = requested.values.clone();
        let mut definition = requested.clone();
        definition.values = plan.values;
        let values = definition.values.len();
        let mut cache = Self {
            headers,
            row_axis: Axis::new(definition.rows.len()),
            col_axis: Axis::new(definition.columns.len()),
            row_leaf: vec![NO_GROUP; rows],
            col_leaf: vec![NO_GROUP; rows],
            contribution_kinds: vec![CONTRIBUTION_BLANK; rows * values],
            contribution_payloads: vec![0; rows * values],
            key_errors: BTreeMap::new(),
            texts: TextIds::default(),
            pairs: FxHashMap::default(),
            pair_rows: Vec::new(),
            free_pairs: Vec::new(),
            partials: Vec::new(),
            changed_pairs: Vec::new(),
            relayout: true,
            keys: Vec::with_capacity(definition.rows.len().max(definition.columns.len())),
            row_path: Vec::new(),
            col_path: Vec::new(),
            folded: String::new(),
            value_filtered,
            has_row_filters: definition.has_row_filters(),
            groups,
            source_width,
            aggregated: plan.aggregated,
            formulas: plan.formulas,
            page_misses: Vec::new(),
            page_bits: Vec::new(),
            ranking: None,
            pages: report_filters(&definition),
            outputs,
            definition,
            #[cfg(test)]
            aggregate_updates: 0,
            #[cfg(test)]
            output_reads: std::cell::Cell::new(0),
        };
        cache.page_misses = vec![0; cache.pages.len()];
        cache.page_bits = vec![0; rows * page_words(cache.pages.len())];

        // Report filters in their own pass, so the grouping loop is the
        // same with or without them.
        if !cache.pages.is_empty() {
            for row in 0..rows {
                cache.track_pages(row, source);
            }
        }
        for row in 0..rows {
            if cache.enter_row(row, source, false) {
                cache.apply_row(row, true, false);
            }
            if cache.group_count() > MAX_PIVOT_GROUPS {
                return Err(FormulaError::Num);
            }
        }
        cache.roll_up();
        Ok(cache)
    }

    /// The groups of each axis that `filters` hide: each item whose
    /// aggregate fails its field's filter, ranked among its siblings. A
    /// filter on a measure or on a field off both axes keeps every item.
    /// Costs one pass over the groups, not the source rows.
    fn hidden_groups(&self, filters: &[ValueFilter]) -> HiddenGroups {
        let mut hidden = HiddenGroups {
            rows: vec![false; self.row_axis.groups.len()],
            columns: vec![false; self.col_axis.groups.len()],
        };
        for filter in filters {
            let Some(ranked) = self.ranked_items(filter) else {
                continue;
            };
            let on_axis = if ranked.on_rows {
                &mut hidden.rows
            } else {
                &mut hidden.columns
            };
            let mut items = ranked.items;
            hide_failing(&mut items, filter.rule, on_axis);
        }
        hidden
    }

    /// Whether source `row` belongs to a group `hidden` hides.
    fn left_out(&self, row: usize, hidden: &HiddenGroups) -> bool {
        let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
        row_leaf != NO_GROUP
            && (self.row_axis.hides(row_leaf, &hidden.rows)
                || self.col_axis.hides(col_leaf, &hidden.columns))
    }

    /// The items of `filter`'s field with their aggregate of its value
    /// field over every item of the other axis; `None` for a measure or a
    /// field off both axes.
    fn ranked_items(&self, filter: &ValueFilter) -> Option<RankedField> {
        self.outputs
            .get(filter.slot)
            .filter(|value| value.measure.is_none())?;
        let level_of = |fields: &[usize]| fields.iter().position(|&field| field == filter.field);
        let (on_rows, level) = match level_of(&self.definition.rows) {
            Some(level) => (true, level),
            None => (false, level_of(&self.definition.columns)?),
        };

        let depth = level as u32 + 1;
        let items = (0u32..)
            .zip(&self.axis(on_rows).groups)
            .filter(|(_, entry)| entry.depth == depth && entry.rows > 0)
            .map(|(group, entry)| {
                let pair = if on_rows {
                    (group, ROOT)
                } else {
                    (ROOT, group)
                };
                let number = match self.slot_value(filter.slot, pair) {
                    Value::Number(number) => Some(number),
                    Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
                };
                RankedItem {
                    parent: entry.parent,
                    group,
                    number,
                }
            })
            .collect();
        Some(RankedField { on_rows, items })
    }

    /// The aggregate of output slot `slot` over the pair of `groups` (row
    /// group, column group): blank for a pair without rows or a measure,
    /// `#NAME?` for a calculated field whose formula does not parse.
    fn slot_value(&self, slot: usize, groups: (u32, u32)) -> Value {
        let Some(value) = self.outputs.get(slot) else {
            return Value::Blank;
        };
        let Some(&pair) = self.pairs.get(&pair_key(groups.0, groups.1)) else {
            return Value::Blank;
        };
        let base = pair as usize * self.definition.values.len();
        if let Some(calculated) = value.calculated(self.source_width + self.groups.len()) {
            let Some(Some(parsed)) = self.formulas.get(calculated) else {
                return Value::Error(FormulaError::Name);
            };
            return parsed.formula.evaluate(&|operand| {
                parsed.sums.get(operand).map_or(Value::Blank, |&sum| {
                    self.partials[base + sum as usize].result(Aggregation::Sum)
                })
            });
        }
        match self.aggregated.get(slot) {
            Some(&Some(aggregated)) => {
                self.partials[base + aggregated as usize].result(value.aggregation)
            }
            _ => Value::Blank,
        }
    }

    /// Adds the aggregates of every leaf pair, which the build filled, to
    /// the pairs of all their ancestor groups: first up the row axis for each
    /// leaf column group, then up the column axis for every row group. Each
    /// pair merges into its parent pair once, where adding each row to every
    /// pair on its paths updates `levels × levels` pairs per row.
    fn roll_up(&mut self) {
        let mut row_level: Vec<SlotPair> = self
            .pairs
            .iter()
            .map(|(&key, &slot)| {
                let (row_group, col_group) = pair_groups(key);
                SlotPair {
                    row_group,
                    col_group,
                    slot,
                }
            })
            .collect();
        let mut leaf_columns = Vec::with_capacity(row_level.len());
        while row_level.first().is_some_and(|pair| pair.row_group != ROOT) {
            let parents = self.merge_level(&row_level, true);
            leaf_columns.append(&mut row_level);
            row_level = parents;
        }
        leaf_columns.append(&mut row_level);

        let mut col_level = leaf_columns;
        while col_level.first().is_some_and(|pair| pair.col_group != ROOT) {
            col_level = self.merge_level(&col_level, false);
        }
    }

    /// Merges each pair of `level`, whose groups on the rolled axis share
    /// one depth, into the pair with the parent group on that axis. Returns
    /// the pairs this created.
    fn merge_level(&mut self, level: &[SlotPair], on_rows: bool) -> Vec<SlotPair> {
        let values = self.definition.values.len();
        let mut created = Vec::new();
        for pair in level {
            let (row_parent, col_parent) = if on_rows {
                (
                    self.row_axis.groups[pair.row_group as usize].parent,
                    pair.col_group,
                )
            } else {
                (
                    pair.row_group,
                    self.col_axis.groups[pair.col_group as usize].parent,
                )
            };
            let rows = self.pair_rows[pair.slot as usize];
            let target = if let Some(&target) = self.pairs.get(&pair_key(row_parent, col_parent)) {
                self.pair_rows[target as usize] += rows;
                target
            } else {
                let target = self.new_pair(row_parent, col_parent, rows);
                created.push(SlotPair {
                    row_group: row_parent,
                    col_group: col_parent,
                    slot: target,
                });
                target
            };
            let (from, to) = (pair.slot as usize * values, target as usize * values);
            for index in 0..values {
                let partial = std::mem::take(&mut self.partials[from + index]);
                self.partials[to + index].merge(&partial);
                self.partials[from + index] = partial;
            }
        }
        created
    }

    const fn group_count(&self) -> usize {
        self.row_axis.live + self.col_axis.live
    }

    /// The pivot's error: a key error in the source, or too many groups.
    pub(crate) fn error(&self) -> Option<FormulaError> {
        if let Some((_, &error)) = self.key_errors.first_key_value() {
            return Some(error);
        }
        (self.group_count() > MAX_PIVOT_GROUPS).then_some(FormulaError::Num)
    }

    /// Replaces the contribution of each row in `rows` (ascending, no
    /// repeats, inside the source the cache was built from) with its current
    /// values. With value filters, the twin updates the same rows and ranks
    /// the items again; only when the items a filter hides change does every
    /// source row whose item came in or went out update too.
    pub(crate) fn update_rows(&mut self, rows: &[u32], source: &impl PivotSource) {
        let groups = Rc::clone(&self.groups);
        self.update_grouped_rows(rows, &GroupedSource::new(source, &groups));
    }

    /// Whether this cache groups so few source rows that building it again
    /// costs less than [`Self::refilter`]'s pass over every source row, as
    /// after a click that keeps one slicer item.
    pub(crate) fn groups_few_rows(&self) -> bool {
        let grouped_rows = self.row_axis.groups[ROOT as usize].rows as usize;
        grouped_rows * FEW_GROUPED_ROWS_DIVISOR < self.row_leaf.len()
    }

    /// Takes the row filters of `next` (keep-lists, date ranges and label
    /// filters, grouped fields numbered as saved) in one pass over the
    /// source rows. When few rows change, only they leave or enter their
    /// groups: ticking one more item of a multi-select slicer moves that
    /// item's rows. When a move would cost more than grouping the rows left,
    /// the cache is built again from that pass without testing the filters
    /// a second time. The rest of `next` must equal the cache's definition,
    /// and neither has value filters. Returns `false` when that build fails;
    /// the caller then builds the cache from scratch, which reports the error.
    pub(crate) fn refilter(&mut self, next: &PivotDefinition, source: &impl PivotSource) -> bool {
        if next
            .max_field()
            .is_some_and(|field| field >= source.width())
        {
            return false;
        }
        let resolved = next.with_grouped_fields(self.source_width);
        self.definition.filters.clone_from(&resolved.filters);
        self.definition
            .date_filters
            .clone_from(&resolved.date_filters);
        self.definition
            .label_filters
            .clone_from(&resolved.label_filters);
        self.has_row_filters = self.definition.has_row_filters();
        // Report filters keep a bit per source row and filter. When the
        // filters that are report filters change, the caller builds anew.
        if report_filters(&self.definition) != self.pages {
            return false;
        }
        let groups = Rc::clone(&self.groups);
        // Through the grouped source only, as edits read it: one more
        // instantiation of the row updates for the plain source changed how
        // the build loop inlined, and cost a build about 5%.
        self.refilter_rows(
            &resolved,
            &GroupedSource::new(source, &groups),
            Rc::clone(&groups),
        )
    }

    /// [`Self::refilter`] of a `resolved` definition, read from `source`
    /// with the cache's `groups`.
    fn refilter_rows(
        &mut self,
        resolved: &PivotDefinition,
        source: &impl PivotSource,
        groups: Rc<[FieldGroup]>,
    ) -> bool {
        // A row passed the old filters when it entered its groups or holds
        // a key error.
        let has_key_errors = !self.key_errors.is_empty();
        let passed = |cache: &Self, row: usize| {
            cache.row_leaf[row] != NO_GROUP
                || (has_key_errors && cache.key_errors.contains_key(&(row as u32)))
        };
        let mut left_out = vec![false; self.row_leaf.len()];
        let (mut kept, mut moved) = (0, 0);
        let has_pages = !self.pages.is_empty();
        for (row, is_left_out) in left_out.iter_mut().enumerate() {
            // A report filter's new items change which rows it leaves out.
            if has_pages {
                self.track_pages(row, source);
            }
            let passes = self.passes_filters(row, source);
            *is_left_out = !passes;
            kept += usize::from(passes);
            moved += usize::from(passed(self, row) != passes);
        }
        if moved * MOVE_COST <= kept {
            // Listed only now: a rebuild needs no list of the moved rows.
            let moved_rows: Vec<u32> = (0..left_out.len())
                .filter(|&row| passed(self, row) == left_out[row])
                .map(|row| row as u32)
                .collect();
            self.update_grouped_rows(&moved_rows, source);
            return true;
        }
        // Same value fields, so the measure names the store gave them stay.
        let outputs = std::mem::take(&mut self.outputs);
        // Free the old rows before the build allocates new ones, as a build
        // from scratch does; a failed build leaves the caller to rebuild.
        self.row_leaf = Vec::new();
        self.col_leaf = Vec::new();
        self.contribution_kinds = Vec::new();
        self.contribution_payloads = Vec::new();
        self.pairs = FxHashMap::default();
        self.pair_rows = Vec::new();
        let Ok(mut rebuilt) = Self::build_leaving_out(resolved, source, groups, left_out) else {
            return false;
        };
        // The pass decided the rows; later edits test the filters again.
        rebuilt.value_filtered = Vec::new();
        rebuilt.outputs = outputs;
        *self = rebuilt;
        true
    }

    /// [`Self::update_rows`] from a source with the grouped fields.
    fn update_grouped_rows(&mut self, rows: &[u32], source: &impl PivotSource) {
        let Some(mut ranking) = self.ranking.take() else {
            self.update_source_rows(rows, source);
            return;
        };
        ranking.twin.update_grouped_rows(rows, source);
        // A group created or removed may reuse an id, so ids then compare
        // nothing: every row checks its state.
        let regrouped = std::mem::replace(&mut ranking.twin.relayout, false);
        let hidden = ranking.twin.hidden_groups(&self.definition.value_filters);
        let changed: Vec<u32> = if !regrouped && hidden == ranking.hidden {
            rows.to_vec()
        } else {
            (0..self.value_filtered.len() as u32)
                .filter(|&row| {
                    rows.binary_search(&row).is_ok()
                        || ranking.twin.left_out(row as usize, &hidden)
                            != self.value_filtered[row as usize]
                })
                .collect()
        };
        ranking.hidden = hidden;
        for &row in &changed {
            self.value_filtered[row as usize] =
                ranking.twin.left_out(row as usize, &ranking.hidden);
        }
        self.ranking = Some(ranking);
        self.update_source_rows(&changed, source);
    }

    /// [`Self::update_rows`] of a cache without value filters, or of the
    /// rows whose filter state a value-filtered cache has set.
    fn update_source_rows(&mut self, rows: &[u32], source: &impl PivotSource) {
        let mut row_orphans = Vec::new();
        let mut col_orphans = Vec::new();
        for &row in rows {
            let index = row as usize;
            self.track_pages(index, source);
            let keys_read = match self.update_values(index, source) {
                RowUpdate::InPlace => continue,
                RowUpdate::KeysRead => true,
                RowUpdate::Skipped => false,
            };
            let row_leaf = self.row_leaf[index];
            let col_leaf = self.col_leaf[index];
            self.remove_row(index);
            if keys_read {
                // The check passed the filters and left the row's keys,
                // free of errors, in `self.keys`: enter them without a
                // second read.
                if self.enter_row(index, source, true) {
                    self.apply_row(index, true, true);
                }
            } else {
                self.add_row(index, source);
            }

            // Keep the old axis membership until the replacement enters:
            // changing a singleton's value must not destroy its layout.
            if row_leaf == NO_GROUP {
                continue;
            }

            let kept_row = self.row_leaf[index];
            let kept_col = self.col_leaf[index];
            self.relayout |= self
                .row_axis
                .leave(row_leaf, row, kept_row, &mut row_orphans);
            self.relayout |= self
                .col_axis
                .leave(col_leaf, row, kept_col, &mut col_orphans);
        }

        // Later rows of the batch still had their old groups while earlier
        // rows left, so find new label rows only now.
        self.relayout |=
            self.row_axis
                .adopt_donors(&row_orphans, &self.row_leaf, &self.definition.rows, source);
        self.relayout |= self.col_axis.adopt_donors(
            &col_orphans,
            &self.col_leaf,
            &self.definition.columns,
            source,
        );
    }

    /// Reads the headers again; a changed header changes the output labels.
    /// Calculated fields keep their names, after the source's headers.
    pub(crate) fn update_headers(&mut self, source: &impl PivotSource) {
        let groups = Rc::clone(&self.groups);
        let grouped = GroupedSource::new(source, &groups);
        for (field, header) in self.headers.iter_mut().enumerate().take(grouped.width()) {
            let current = grouped.header(field);
            if *header != current {
                *header = current;
                self.relayout = true;
            }
        }
    }

    fn add_row(&mut self, row: usize, source: &impl PivotSource) {
        if self.enter_row(row, source, false) {
            self.apply_row(row, true, true);
        }
    }

    /// Groups `row` on both axes and records its contributions, without
    /// adding them to any pair. Returns whether the row passed the filters
    /// and its keys hold no error. With `keys_ready`, the caller has checked
    /// both and left the keys in `self.keys`.
    fn enter_row(&mut self, row: usize, source: &impl PivotSource, keys_ready: bool) -> bool {
        if !keys_ready {
            if !self.passes_filters(row, source) {
                return false;
            }
            // Read and check every key first, so a key error leaves both
            // axes as they were.
            if let Err(error) = self.read_keys(row, source) {
                self.key_errors.insert(row as u32, error);
                return false;
            }
        }
        let keys = std::mem::take(&mut self.keys);
        let (row_keys, col_keys) = keys.split_at(self.definition.rows.len());
        let (row_leaf, row_changed) = self.row_axis.enter(row_keys, row as u32);
        let (col_leaf, col_changed) = self.col_axis.enter(col_keys, row as u32);
        self.keys = keys;
        self.relayout |= row_changed || col_changed;
        self.row_leaf[row] = row_leaf;
        self.col_leaf[row] = col_leaf;

        let values = self.definition.values.len();
        for (index, value) in self.definition.values.iter().enumerate() {
            let (kind, payload) = contribution(
                value.aggregation,
                source.value(row, value.field),
                &mut self.folded,
                &mut self.texts,
            );
            self.contribution_kinds[row * values + index] = kind;
            self.contribution_payloads[row * values + index] = payload;
        }
        true
    }

    /// Reads `row`'s row and column keys into `self.keys`, stopping at the
    /// first key that holds an error.
    fn read_keys(&mut self, row: usize, source: &impl PivotSource) -> Result<(), FormulaError> {
        let mut keys = std::mem::take(&mut self.keys);
        keys.clear();
        let mut result = Ok(());
        for &field in self.definition.rows.iter().chain(&self.definition.columns) {
            let value = source.value(row, field);
            if let Err(error) = key_part(&value) {
                result = Err(error);
                break;
            }
            keys.push(value);
        }
        self.keys = keys;
        result
    }

    /// Whether `row` passes every filter. Filters of a grouped field
    /// compare the item text the output shows. Inlined into the build loop,
    /// as it was before the refilter pass became one more caller.
    #[inline(always)]
    fn passes_filters(&mut self, row: usize, source: &impl PivotSource) -> bool {
        if self.value_filtered.get(row).copied().unwrap_or(false) {
            return false;
        }
        if !self.has_row_filters {
            return true;
        }
        let (groups, width) = (&self.groups, self.source_width);
        let item = |field: usize| item_label(groups, width, field, source.value(row, field));
        self.definition
            .filters
            .iter()
            .all(|filter| filter.keeps(&item(filter.field), &mut self.folded))
            && (self.definition.date_filters.is_empty() || self.passes_dates(row, source))
            && self
                .definition
                .label_filters
                .iter()
                .all(|filter| filter.keeps(&item(filter.field)))
    }

    /// Whether `row` passes every date filter; kept out of
    /// [`Self::passes_filters`] so a pivot without them pays one check.
    #[inline(never)]
    fn passes_dates(&self, row: usize, source: &impl PivotSource) -> bool {
        self.definition
            .date_filters
            .iter()
            .all(|filter| filter.keeps(&source.value(row, filter.field)))
    }

    /// Replaces the values `row` contributes when its keys and filter fields
    /// keep it in its groups: each pair on its paths takes the old values
    /// out and the new ones in with one lookup, where leaving and entering
    /// the groups looks every pair up twice. Any other row changes nothing;
    /// see [`RowUpdate`] for what it leaves behind.
    fn update_values(&mut self, row: usize, source: &impl PivotSource) -> RowUpdate {
        let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
        let values = self.definition.values.len();
        if values > IN_PLACE_VALUES || row_leaf == NO_GROUP || !self.passes_filters(row, source) {
            return RowUpdate::Skipped;
        }
        if self.read_keys(row, source).is_err() {
            // The caller's `add_row` reads the keys again and records the error.
            return RowUpdate::Skipped;
        }
        let (row_keys, col_keys) = self.keys.split_at(self.definition.rows.len());
        let kept = self.row_axis.selects(row_leaf, row_keys, row as u32)
            && self.col_axis.selects(col_leaf, col_keys, row as u32);
        if !kept {
            return RowUpdate::KeysRead;
        }

        let mut contributions = [(CONTRIBUTION_BLANK, 0); IN_PLACE_VALUES];
        for (slot, value) in contributions.iter_mut().zip(&self.definition.values) {
            *slot = contribution(
                value.aggregation,
                source.value(row, value.field),
                &mut self.folded,
                &mut self.texts,
            );
        }
        self.replace_contributions(row, &contributions[..values]);
        RowUpdate::InPlace
    }

    /// Swaps `row`'s recorded contributions for `contributions` in every
    /// pair on its paths, then records them.
    fn replace_contributions(&mut self, row: usize, contributions: &[(u8, u64)]) {
        let mut row_path = std::mem::take(&mut self.row_path);
        let mut col_path = std::mem::take(&mut self.col_path);
        self.row_axis.path(self.row_leaf[row], &mut row_path);
        self.col_axis.path(self.col_leaf[row], &mut col_path);
        let values = self.definition.values.len();
        for &row_group in &row_path {
            for &col_group in &col_path {
                let slot = self.pair_slot(row_group, col_group, false) as usize;
                for (index, value) in self.definition.values.iter().enumerate() {
                    let offset = row * values + index;
                    let old = (
                        self.contribution_kinds[offset],
                        self.contribution_payloads[offset],
                    );
                    let partial = &mut self.partials[slot * values + index];
                    partial.update(value.aggregation, old, row as u32, false);
                    partial.update(value.aggregation, contributions[index], row as u32, true);
                    #[cfg(test)]
                    {
                        self.aggregate_updates += 2;
                    }
                }
                if !self.relayout {
                    self.changed_pairs.push((row_group, col_group));
                }
            }
        }
        self.row_path = row_path;
        self.col_path = col_path;

        for (index, value) in self.definition.values.iter().enumerate() {
            let offset = row * values + index;
            if value.aggregation == Aggregation::DistinctCount
                && self.contribution_kinds[offset] == CONTRIBUTION_TEXT
            {
                self.texts
                    .release(self.contribution_payloads[offset] as u32);
            }
            (
                self.contribution_kinds[offset],
                self.contribution_payloads[offset],
            ) = contributions[index];
        }
    }

    fn remove_row(&mut self, row: usize) {
        if self.key_errors.remove(&(row as u32)).is_some() {
            return;
        }
        if self.row_leaf[row] == NO_GROUP {
            return;
        }
        self.apply_row(row, false, true);

        let values = self.definition.values.len();
        for (index, value) in self.definition.values.iter().enumerate() {
            let offset = row * values + index;
            if value.aggregation == Aggregation::DistinctCount
                && self.contribution_kinds[offset] == CONTRIBUTION_TEXT
            {
                self.texts
                    .release(self.contribution_payloads[offset] as u32);
            }
            self.contribution_kinds[offset] = CONTRIBUTION_BLANK;
            self.contribution_payloads[offset] = 0;
        }

        self.row_leaf[row] = NO_GROUP;
        self.col_leaf[row] = NO_GROUP;
    }

    /// Adds or removes `row`'s contribution in every pair of its row and
    /// column groups, at every level, or with `every_level` false in its
    /// leaf pair only, which a build rolls up later. The build shares this
    /// loop instead of a loop of its own, so the always-inlined pair lookup
    /// and aggregate update are not expanded into one more loop body.
    fn apply_row(&mut self, row: usize, adding: bool, every_level: bool) {
        let mut row_path = std::mem::take(&mut self.row_path);
        let mut col_path = std::mem::take(&mut self.col_path);
        if every_level {
            self.row_axis.path(self.row_leaf[row], &mut row_path);
            self.col_axis.path(self.col_leaf[row], &mut col_path);
        } else {
            row_path.clear();
            row_path.push(self.row_leaf[row]);
            col_path.clear();
            col_path.push(self.col_leaf[row]);
        }

        let values = self.definition.values.len();
        for &row_group in &row_path {
            for &col_group in &col_path {
                let slot = self.pair_slot(row_group, col_group, adding);
                for (index, value) in self.definition.values.iter().enumerate() {
                    let contribution = (
                        self.contribution_kinds[row * values + index],
                        self.contribution_payloads[row * values + index],
                    );
                    self.partials[slot as usize * values + index].update(
                        value.aggregation,
                        contribution,
                        row as u32,
                        adding,
                    );
                    #[cfg(test)]
                    {
                        self.aggregate_updates += 1;
                    }
                }
                if !adding {
                    self.release_pair(row_group, col_group, slot);
                }
                // A relayout writes every group; retaining per-row changes
                // during a build would otherwise grow with the source.
                if !self.relayout {
                    self.changed_pairs.push((row_group, col_group));
                }
            }
        }

        self.row_path = row_path;
        self.col_path = col_path;
    }

    // Inline at both callers, as `Partial::update` is.
    #[inline(always)]
    fn pair_slot(&mut self, row_group: u32, col_group: u32, adding: bool) -> u32 {
        if let Some(&slot) = self.pairs.get(&pair_key(row_group, col_group)) {
            if adding {
                self.pair_rows[slot as usize] += 1;
            }
            return slot;
        }
        debug_assert!(adding, "a removed row's pairs exist");
        self.new_pair(row_group, col_group, 1)
    }

    /// Gives the pair of `row_group` and `col_group` a slot of empty
    /// aggregates, counting `rows` rows.
    fn new_pair(&mut self, row_group: u32, col_group: u32, rows: u32) -> u32 {
        let slot = if let Some(slot) = self.free_pairs.pop() {
            self.pair_rows[slot as usize] = rows;
            slot
        } else {
            self.pair_rows.push(rows);
            let values = self.definition.values.len();
            self.partials
                .resize_with(self.partials.len() + values, Partial::default);
            (self.pair_rows.len() - 1) as u32
        };
        self.pairs.insert(pair_key(row_group, col_group), slot);
        slot
    }

    fn release_pair(&mut self, row_group: u32, col_group: u32, slot: u32) {
        let rows = &mut self.pair_rows[slot as usize];
        *rows -= 1;
        if *rows == 0 {
            self.pairs.remove(&pair_key(row_group, col_group));
            let values = self.definition.values.len();
            for partial in &mut self.partials[slot as usize * values..(slot as usize + 1) * values]
            {
                *partial = Partial::default();
            }
            self.free_pairs.push(slot);
        }
    }

    /// The sort-by-value order of the row (`on_rows`) or column axis: each
    /// sorted level's direction and the sort value of its groups, the
    /// aggregate of the sort's value field in the other axis's item it
    /// names.
    fn value_order(&self, on_rows: bool) -> ValueOrder {
        let axis = self.axis(on_rows);
        let mut order = ValueOrder {
            levels: vec![None; axis.width],
            values: Vec::new(),
        };
        let sorts = self.definition.value_sorts.iter();
        for sort in sorts.filter(|sort| sort.on_rows == on_rows) {
            let (Some(level), Some(other)) = (
                order.levels.get_mut(sort.level),
                self.item_path(!on_rows, &sort.path),
            ) else {
                continue;
            };
            *level = Some(sort.descending);
            order.values.resize(axis.groups.len(), Value::Blank);
            for (group, entry) in (0u32..).zip(&axis.groups) {
                if entry.depth as usize == sort.level + 1 && entry.rows > 0 {
                    let pair = if on_rows {
                        (group, other)
                    } else {
                        (other, group)
                    };
                    order.values[group as usize] = self.slot_value(sort.slot, pair);
                }
            }
        }
        order
    }

    /// The group of the row (`on_rows`) or column axis whose items, as the
    /// output shows them, are `path`, outer first; the root for no items.
    fn item_path(&self, on_rows: bool, path: &[Value]) -> Option<u32> {
        path.iter()
            .enumerate()
            .try_fold(ROOT, |parent, (level, item)| {
                self.child_shown_as(on_rows, parent, level, item)
            })
    }

    /// The child of `parent` at axis level `level` whose item, as the output
    /// shows it, equals `item` without case.
    fn child_shown_as(
        &self,
        on_rows: bool,
        parent: u32,
        level: usize,
        item: &Value,
    ) -> Option<u32> {
        key_part(item).ok()?;
        (0u32..)
            .zip(&self.axis(on_rows).groups)
            .find_map(|(group, entry)| {
                let shown = self.shown_label(on_rows, level, entry.label.clone());
                (entry.parent == parent
                    && entry.rows > 0
                    && key_part(&shown).is_ok()
                    && compare_group_values(&shown, item).is_eq())
                .then_some(group)
            })
    }

    /// Each output slot's cells as its Show Values As calculation shows
    /// them, for the `rows` and `cols` groups in output order (see
    /// [`PivotLayout::shown`]); empty when every slot shows its aggregates.
    fn shown_values(
        &self,
        rows: &[u32],
        cols: &[u32],
        orders: &[AxisOrder<'_>; 2],
    ) -> Vec<Vec<Value>> {
        if self.outputs.iter().all(|value| value.show_as.is_none()) {
            return Vec::new();
        }
        let row_axis = self.show_as_axis(true, &orders[0]);
        let col_axis = self.show_as_axis(false, &orders[1]);
        (0..self.outputs.len())
            .map(|slot| {
                let Some(show) = self.outputs[slot].show_as.as_deref() else {
                    return Vec::new();
                };
                let mut grid = ShowAsGrid::new(&row_axis, &col_axis, |row, col| {
                    self.slot_value(slot, (row, col))
                });
                let mut cells = Vec::with_capacity(rows.len() * cols.len());
                for &row in rows {
                    for &col in cols {
                        cells.push(grid.cell(show, row, col));
                    }
                }
                cells
            })
            .collect()
    }

    /// The tree of the row (`on_rows`) or column axis for Show Values As:
    /// every group with rows, in output order, keyed by its item as the
    /// output shows it, so a base item names a grouped field's item by text.
    fn show_as_axis(&self, on_rows: bool, order: &AxisOrder<'_>) -> ShowAsAxis {
        let axis = self.axis(on_rows);
        let groups: Vec<_> = axis
            .ordered(order, true, true, false)
            .into_iter()
            .filter(|&group| group != ROOT)
            .map(|group| {
                let entry = &axis.groups[group as usize];
                let label =
                    self.shown_label(on_rows, entry.depth as usize - 1, entry.label.clone());
                (group, entry.parent, entry.depth, label)
            })
            .collect();
        ShowAsAxis::new(
            axis.groups.len(),
            groups
                .iter()
                .map(|(group, parent, depth, label)| (*group, *parent, *depth, label)),
        )
    }

    /// The caption of value field `slot` in output order: its custom name
    /// (a measure's name), or "Sum of Field".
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

    /// Whether `wanted` is the caption of value field `slot`, without case.
    /// An ASCII caption "Sum of Field" is matched part by part instead of
    /// being built.
    fn caption_is(&self, slot: usize, wanted: &str) -> bool {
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

    /// `GETPIVOTDATA`: the value cell of `data_field` in the row and column
    /// groups that `items` name. `data_field` is a value field's caption, or
    /// the source field it aggregates. Each item names a row or column field
    /// and one of its keys; the fields named on each axis must be its outer
    /// levels, so they name a group the output shows. Anything the output
    /// does not show is `#REF!`, as in Excel. Names compare without case.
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
        let named = items.iter().filter(|(field, _)| {
            let on = |fields: &[usize]| {
                fields
                    .iter()
                    .any(|&index| same_name(&field_name_ref(&self.headers[index], index), field))
            };
            on(&definition.rows) || on(&definition.columns)
        });
        if named.count() != items.len() {
            return Err(FormulaError::Ref);
        }

        let offset = layout
            .value_offset(row_group, col_group, slot)
            .ok_or(FormulaError::Ref)?;
        let value = if self.outputs[slot].measure.is_some() {
            measure_value(offset)
        } else {
            self.cell(layout, offset)
        };
        match value {
            Value::Blank => Err(FormulaError::Ref),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Error(_) => Ok(value),
        }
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
            if ended || matching.next().is_some() {
                return Err(FormulaError::Ref);
            }

            let found = if field >= self.source_width {
                self.child_shown_as(on_rows, group, level, item)
            } else {
                #[expect(clippy::map_err_ignore, reason = "an unkeyable item is #REF!")]
                let part = key_part(item).map_err(|_| FormulaError::Ref)?;
                axis.find(group, key_hash(group, &part), item)
            };
            group = found.ok_or(FormulaError::Ref)?;
        }
        Ok(group)
    }

    /// Forgets the changes since the last call, for a caller that lays the
    /// whole output out again anyway.
    pub(crate) fn clear_changes(&mut self) {
        self.changed_pairs.clear();
        self.relayout = false;
    }

    pub(crate) fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.row_axis.retained_bytes()
            + self.col_axis.retained_bytes()
            + (self.row_leaf.capacity() + self.col_leaf.capacity()) * size_of::<u32>()
            + self.contribution_kinds.capacity()
            + self.contribution_payloads.capacity() * size_of::<u64>()
            + self.key_errors.len() * (size_of::<u32>() + size_of::<FormulaError>())
            + self.texts.retained_bytes()
            + self.pairs.capacity() * (size_of::<u64>() + size_of::<u32>() + 1)
            + (self.pair_rows.capacity() + self.free_pairs.capacity()) * size_of::<u32>()
            + self.partials.capacity() * size_of::<Partial>()
            + self
                .partials
                .iter()
                .map(Partial::retained_bytes)
                .sum::<usize>()
            + self.changed_pairs.capacity() * size_of::<(u32, u32)>()
            + self.headers.capacity() * size_of::<Value>()
            + text_bytes(&self.headers)
            + self.definition.retained_bytes()
            + value_bytes(&self.outputs)
            + self.keys.capacity() * size_of::<Value>()
            + (self.row_path.capacity() + self.col_path.capacity()) * size_of::<u32>()
            + self.folded.capacity()
            + self.page_misses.capacity() * size_of::<u32>()
            + self.page_bits.capacity() * size_of::<u64>()
            + self.pages.capacity() * size_of::<usize>()
            + self.ranking.as_ref().map_or(0, |ranking| {
                ranking.twin.retained_bytes()
                    + ranking.hidden.rows.capacity()
                    + ranking.hidden.columns.capacity()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Source {
        rows: usize,
        reads: Cell<usize>,
        changed: bool,
    }

    impl PivotSource for Source {
        fn rows(&self) -> usize {
            self.rows
        }
        fn width(&self) -> usize {
            3
        }
        fn header(&self, field: usize) -> Value {
            Value::text(format!("Field{field}"))
        }
        fn value(&self, row: usize, field: usize) -> Value {
            self.reads.set(self.reads.get() + 1);
            Value::number(match field {
                0 => row as f64,
                1 => (row % 10) as f64,
                _ => {
                    if self.changed && row == 0 {
                        99.0
                    } else {
                        1.0
                    }
                }
            })
        }
    }

    fn definition() -> PivotDefinition {
        PivotDefinition {
            rows: vec![0],
            columns: vec![1],
            values: vec![PivotValue {
                field: 2,
                aggregation: Aggregation::Sum,
                name: None,
                measure: None,
                show_as: None,
            }],
            filters: Vec::new(),
            date_filters: Vec::new(),
            label_filters: Vec::new(),
            value_filters: Vec::new(),
            row_descending: vec![false],
            column_descending: vec![false],
            row_totals: true,
            column_totals: true,
            options: OutputOptions::uniform(1, 1, true, false),
            groups: Vec::new(),
            calculated: Vec::new(),
            value_sorts: Vec::new(),
        }
    }

    /// Source reads of a one-row value edit in a source of `rows` rows.
    fn singleton_edit_reads(rows: usize) -> usize {
        let mut source = Source {
            rows,
            reads: Cell::new(0),
            changed: false,
        };
        let mut cache = PivotCache::build(&definition(), &source).expect("valid pivot");
        let layout = cache.layout().expect("bounded layout");
        cache.clear_changes();

        source.reads.set(0);
        source.changed = true;
        cache.update_rows(&[0], &source);

        let offsets = cache
            .take_changes(&layout)
            .expect("unchanged axes retain layout");
        assert!(offsets
            .iter()
            .any(|&offset| cache.cell(&layout, offset) == Value::number(99.0)));
        source.reads.get()
    }

    #[test]
    fn singleton_value_edit_work_does_not_grow_with_rows() {
        assert_eq!(singleton_edit_reads(100), singleton_edit_reads(10_000));
    }

    #[test]
    fn pivot_bounds_reject_too_many_groups_and_cells() {
        let source = Source {
            rows: MAX_PIVOT_GROUPS,
            reads: Cell::new(0),
            changed: false,
        };
        assert!(matches!(
            PivotCache::build(&definition(), &source),
            Err(FormulaError::Num)
        ));

        let source = Source {
            rows: 1000,
            reads: Cell::new(0),
            changed: false,
        };
        let mut definition = definition();
        definition.columns = vec![0];
        let cache = PivotCache::build(&definition, &source).expect("groups fit");
        assert!(matches!(cache.layout(), Err(FormulaError::Num)));
    }

    /// The reference filter check: a scan of every value in `keep`.
    fn scanned_keeps(keep: &[Value], value: &Value) -> bool {
        let Ok(part) = key_part(value) else {
            return false;
        };
        keep.iter().any(|kept| {
            key_part(kept).is_ok_and(|kept_part| kept_part == part)
                && compare_group_values(kept, value).is_eq()
        })
    }

    #[test]
    fn bucketed_filter_keeps_the_rows_a_keep_list_scan_keeps() {
        let values = [
            Value::Blank,
            Value::Number(0.0),
            Value::Number(-0.0),
            Value::Number(1.0),
            Value::Number(2.5),
            Value::Number(f64::INFINITY),
            Value::text(""),
            Value::text("apple"),
            Value::text("APPLE"),
            Value::text("Banana"),
            Value::text("ΣΑΣ"),
            Value::text("σας"),
            Value::Bool(false),
            Value::Bool(true),
            Value::Error(FormulaError::DivZero),
        ];
        let keep_lists = [
            Vec::new(),
            values.to_vec(),
            vec![Value::Blank],
            vec![Value::Number(0.0)],
            vec![Value::Number(-0.0)],
            vec![Value::Bool(false)],
            vec![Value::text("")],
            vec![Value::text("Apple")],
            vec![Value::text("ΣΑΣ")],
            vec![
                Value::Error(FormulaError::DivZero),
                Value::Number(f64::INFINITY),
            ],
            vec![Value::Number(1.0), Value::text("BANANA"), Value::Bool(true)],
        ];

        let mut folded = String::new();
        for keep in keep_lists {
            let filter = PivotFilter::new(0, keep.clone());
            for value in &values {
                assert_eq!(
                    filter.keeps(value, &mut folded),
                    scanned_keeps(&keep, value),
                    "keep {keep:?}, value {value:?}"
                );
            }
        }

        let apple = PivotFilter::new(0, vec![Value::text("Apple")]);
        assert!(apple.keeps(&Value::text("APPLE"), &mut folded));
        let zero = PivotFilter::new(0, vec![Value::Number(0.0)]);
        assert!(zero.keeps(&Value::Number(-0.0), &mut folded));
        let error = PivotFilter::new(0, vec![Value::Error(FormulaError::DivZero)]);
        assert!(!error.keeps(&Value::Error(FormulaError::DivZero), &mut folded));
    }

    /// 2^53: past it, consecutive numbers are 2 apart.
    const TWO_POW_53: f64 = 9_007_199_254_740_992.0;

    fn exact_sum(numbers: &[f64]) -> ExactSum {
        let mut sum = ExactSum::default();
        for &number in numbers {
            sum.add(number);
        }
        sum
    }

    /// Removes `numbers` and requires the empty sum to free its heap block.
    fn remove_all(sum: &mut ExactSum, numbers: &[f64]) {
        for &number in numbers {
            sum.add(-number);
        }

        assert_eq!(sum.value(), 0.0);
        assert!(sum.spilled.is_none());
    }

    #[test]
    fn exact_sum_rounds_once_past_a_rounding_tie() {
        let numbers = [1e16, 1.0, 1e-16];
        let mut sum = exact_sum(&numbers);
        assert!(sum.spilled.is_some(), "three partials do not fit inline");
        assert_eq!(sum.value(), 10_000_000_000_000_002.0);
        remove_all(&mut sum, &numbers);

        let numbers = [TWO_POW_53, 1.0, 2f64.powi(-100)];
        let mut sum = exact_sum(&numbers);
        assert_eq!(sum.value(), TWO_POW_53 + 2.0);
        remove_all(&mut sum, &numbers);
    }

    #[test]
    fn exact_sum_removal_restores_a_cancelled_sum() {
        let mut sum = exact_sum(&[1.0, 1e100, 1.0, -1e100]);
        assert_eq!(sum.value(), 2.0);

        sum.add(-1.0);
        assert_eq!(sum.value(), 1.0);

        remove_all(&mut sum, &[1.0, 1e100, -1e100]);
    }

    #[test]
    fn fold_case_equals_to_lowercase() {
        let mut folded = String::from("left over");
        for text in ["", "EMEA", "Desk Lamp 2", "ÉCOLE", "ΟΔΟΣ ΟΔΟΣ", "İstanbul"] {
            fold_case(text, &mut folded);
            assert_eq!(folded, text.to_lowercase(), "{text}");
        }
    }
}
