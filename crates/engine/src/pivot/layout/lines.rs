//! The lines of an axis, in the order in which they are shown.

use rustc_hash::FxHashMap;

use super::super::axis::{Axis, ROOT};
use super::super::order::AxisOrder;
use super::options::{Collapsed, Form, LevelOptions};
use crate::convert::{u16_from_usize, u32_from_usize, usize_from_u32};
use crate::sorting::sort_indices_by;

/// A field is named by its depth on the axis, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::pivot) enum Level {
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
pub(in crate::pivot) const ROOT_LEVEL: u16 = u16::MAX;
pub(super) const NO_CARRY: u16 = u16::MAX;

/// A line is a data row (row axis) or a value column (column axis).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) group: u32,
    /// This is [`NO_SLOT`] unless Σ Values is on the line's axis.
    slot: u16,
    /// This is the axis level of the line's item, or [`ROOT_LEVEL`].
    pub(in crate::pivot) level: u16,
    /// This is the shallowest level whose item starts on this line without a line of its own
    /// (tabular form): that item's label and its descendants' show here.
    pub(in crate::pivot) carry: u16,
    pub(crate) kind: LineKind,
}

impl Line {
    pub(in crate::pivot) fn slot(self) -> Option<usize> {
        (self.slot != NO_SLOT).then_some(usize::from(self.slot))
    }

    pub(in crate::pivot) const fn shows_values(self) -> bool {
        matches!(self.kind, LineKind::Item | LineKind::Total)
    }
}

pub(super) fn axis_levels(fields: usize, values: u16, position: usize) -> Vec<Level> {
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
pub(in crate::pivot) struct Siblings {
    /// The root is left out. The children of group `g` are `groups[spans[g].0..spans[g].1]`.
    pub(in crate::pivot) groups: Vec<u32>,
    spans: ChildSpans,
}

impl Siblings {
    fn span(&self, parent: u32) -> (u32, u32) {
        self.spans.get(&parent).copied().unwrap_or_default()
    }
}

pub(super) struct AxisWalk<'a> {
    pub(super) axis: &'a Axis,
    pub(super) levels: &'a [Level],
    pub(super) options: &'a [LevelOptions],
    pub(super) values_form: Form,
    /// This is 0 when Σ Values is on the other axis.
    pub(super) values: u16,
    /// The index is the field's depth - 1.
    pub(super) collapsed: Vec<Option<&'a Collapsed>>,
    pub(super) siblings: &'a Siblings,
    pub(super) lines: Vec<Line>,
    pub(super) carry: u16,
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

    pub(super) fn walk_root(mut self, totals: bool) -> Vec<Line> {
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
    pub(super) fn siblings(&self, order: &AxisOrder<'_>) -> Siblings {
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
