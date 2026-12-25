//! In which order the items of a field stand: by label, by hand or by a value.

use super::axis::{AxisGroup, ROOT};
use super::cache::PivotCache;
use super::layout::options::ItemOrder;
use super::plan::ValueSort;
use super::show_as::compare_by_value;
use crate::eval::analysis::grouping::{compare_group_values, key_part, same_group_value};
use crate::types::Value;

/// Items are ordered by key in each level's direction, or by value on the levels `sort` names.
pub(super) struct AxisOrder<'a> {
    pub(super) descending: &'a [bool],
    /// The axis's fields come outermost first; `manual` names them.
    pub(super) fields: &'a [usize],
    /// A level sorted by value ignores its manual order.
    pub(super) manual: &'a [ItemOrder],
    pub(super) sort: &'a ValueOrder,
    /// A model pivot leaves out the groups flagged here by id, whose every measure is BLANK. An
    /// empty list leaves out none.
    pub(super) left_out: &'a [bool],
}

impl AxisOrder<'_> {
    /// "(blank)" is the largest label and has no place of its own: descending, it comes first, as
    /// in Excel.
    pub(super) fn compare(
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

#[derive(Default)]
pub(super) struct ValueOrder {
    levels: Vec<Option<bool>>,
    values: Vec<Value>,
}

impl PivotCache {
    /// Gives each sorted level's direction and the sort value of its groups: the aggregate of the
    /// sort's value field in the other axis's item it names.
    pub(super) fn value_order(&self, on_rows: bool) -> ValueOrder {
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
            self.fill_sort_values(on_rows, sort, other, &mut order.values);
        }
        order
    }

    /// A group's sort value is its aggregate paired with the other axis's group `other`.
    fn fill_sort_values(&self, on_rows: bool, sort: &ValueSort, other: u32, values: &mut [Value]) {
        let pair_of = |group| {
            if on_rows {
                (group, other)
            } else {
                (other, group)
            }
        };
        for (group, entry) in (0u32..).zip(&self.axis(on_rows).groups) {
            if entry.depth as usize == sort.level + 1 && entry.rows > 0 {
                values[group as usize] = self.slot_value(sort.slot, pair_of(group));
            }
        }
    }

    /// `path` has the items as the output shows them, outer first. No items give the root.
    fn item_path(&self, on_rows: bool, path: &[Value]) -> Option<u32> {
        path.iter()
            .enumerate()
            .try_fold(ROOT, |parent, (level, item)| {
                self.child_shown_as(on_rows, parent, level, item)
            })
    }

    /// `item` is as the output shows it, or a key: Excel's sort scopes name a year by its key.
    pub(super) fn child_shown_as(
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
                    && (same_group_value(&shown, item) || same_group_value(&entry.label, item)))
                .then_some(group)
            })
    }
}
