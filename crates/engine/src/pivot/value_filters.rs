//! The filters that leave out items by their totals, such as the first ten, and the ranking that an
//! edit takes up again.

use super::axis::{AxisGroup, NO_GROUP, ROOT};
use super::cache::PivotCache;
use crate::convert::usize_from_u32;
use crate::eval::analysis::grouping::compare_group_values;
use crate::types::Value;

/// Excel's Top 10 filter counts items, a percent of the parent's total, or a running sum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum TopBy {
    Items,
    Percent,
    Sum,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ValueRule {
    Equal(f64),
    NotEqual(f64),
    Greater(f64),
    GreaterOrEqual(f64),
    Less(f64),
    LessOrEqual(f64),
    Between(f64, f64),
    NotBetween(f64, f64),
    /// Excel's Top 10 keeps the largest items (or the smallest, `bottom`) among their siblings,
    /// `count` of them or up to `count` percent or sum.
    Top {
        bottom: bool,
        by: TopBy,
        count: f64,
    },
}

impl ValueRule {
    /// Operators 0 to 7 compare (equal, not equal, greater, greater or equal, less, less or equal,
    /// between, not between); 8 to 10 keep the top items, percent or sum and 11 to 13 the bottom
    /// ones.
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

    /// A Top 10 rule ranks siblings instead (see [`keep_top`]).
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

/// Excel's Value Filters: an item stays when its aggregate of value field `slot` (in output order)
/// passes `rule`. Items are compared with their siblings under one parent item, and totals then
/// count only the items that stay, as in Excel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ValueFilter {
    pub(crate) field: usize,
    pub(crate) slot: usize,
    pub(crate) rule: ValueRule,
}

/// The aggregate is there only when it is a number.
struct RankedItem {
    parent: u32,
    group: u32,
    number: Option<f64>,
}

struct RankedField {
    on_rows: bool,
    items: Vec<RankedItem>,
}

/// Marks the groups in `hidden` that `rule` leaves out. A Top 10 rule ranks each item among its
/// siblings under one parent. An item without a number never stays.
fn hide_failing(
    items: &mut [RankedItem],
    rule: ValueRule,
    groups: &[AxisGroup],
    hidden: &mut [bool],
) {
    let ValueRule::Top { bottom, by, count } = rule else {
        for item in items.iter() {
            hidden[item.group as usize] |= !item.number.is_some_and(|number| rule.compares(number));
        }
        return;
    };
    let splits_ties = matches!(by, TopBy::Percent | TopBy::Sum);
    let label = |item: &RankedItem| &groups[usize_from_u32(item.group)].label;

    items.sort_unstable_by(|first, second| {
        first
            .parent
            .cmp(&second.parent)
            .then_with(|| match (first.number, second.number) {
                (Some(low), Some(high)) if bottom => low.total_cmp(&high),
                (Some(low), Some(high)) => high.total_cmp(&low),
                (low, high) => high.is_some().cmp(&low.is_some()),
            })
            // Comparing labels is slow, so only where their order decides
            // which tied item stays.
            .then_with(|| {
                if splits_ties {
                    compare_group_values(label(first), label(second))
                } else {
                    std::cmp::Ordering::Equal
                }
            })
    });

    for siblings in items.chunk_by(|left, right| left.parent == right.parent) {
        keep_top(siblings, by, count, hidden);
    }
}

/// Marks the siblings in `hidden` that a Top 10 rule leaves out. By count, every item tied with the
/// last one kept stays; by percent or sum, Excel stops at the item that reaches the limit and
/// splits a tie.
fn keep_top(siblings: &[RankedItem], by: TopBy, count: f64, hidden: &mut [bool]) {
    let total: f64 = siblings.iter().filter_map(|item| item.number).sum();
    let limit = match by {
        TopBy::Items => count.floor(),
        TopBy::Percent => total.abs() * count / 100.0,
        TopBy::Sum => count,
    };
    let mut reached = 0.0;
    let mut last_kept = None;
    for (rank, item) in siblings.iter().enumerate() {
        let Some(number) = item.number else {
            hidden[item.group as usize] = true;
            continue;
        };
        let keeps = match by {
            TopBy::Items => (rank as f64) < limit || last_kept == Some(number),
            TopBy::Percent | TopBy::Sum => reached < limit,
        };
        if keeps {
            last_kept = Some(number);
        }

        reached += number.abs();
        hidden[item.group as usize] |= !keeps;
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct HiddenGroups {
    pub(super) rows: Vec<bool>,
    pub(super) columns: Vec<bool>,
}

/// What a value-filtered cache keeps to rank its items again on an edit: a twin built without the
/// value filters, which aggregates every item, and the groups the filters hid at the last ranking.
pub(super) struct Ranking {
    pub(super) twin: PivotCache,
    pub(super) hidden: HiddenGroups,
}

impl PivotCache {
    /// Hides each item whose aggregate fails its field's filter, ranked among its siblings. A
    /// filter on a measure or on a field off both axes keeps every item. This costs one pass over
    /// the groups, not the source rows.
    pub(super) fn hidden_groups(&self, filters: &[ValueFilter]) -> HiddenGroups {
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
            let groups = &self.axis(ranked.on_rows).groups;
            let mut items = ranked.items;
            hide_failing(&mut items, filter.rule, groups, on_axis);
        }
        hidden
    }

    pub(super) fn left_out(&self, row: usize, hidden: &HiddenGroups) -> bool {
        let (row_leaf, col_leaf) = (self.row_leaf[row], self.col_leaf[row]);
        row_leaf != NO_GROUP
            && (self.row_axis.hides(row_leaf, &hidden.rows)
                || self.col_axis.hides(col_leaf, &hidden.columns))
    }

    /// Each item has its aggregate over every item of the other axis. Returns `None` for a measure
    /// or a field off both axes.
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
}
