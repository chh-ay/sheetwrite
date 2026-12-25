//! Show Values As and sort by values: a value field's cells as a share of a
//! total, a difference from another item, a running total or a rank, and
//! items ordered by their values, all read from the aggregates of the
//! pivot's other cells.
//!
//! Each calculation reads the aggregate of pairs of row and column groups
//! through a closure, and the shape of both axes through [`ShowAsAxis`],
//! built from the groups in output order. A [`ShowAsGrid`] serves one value
//! field of one layout: it keeps running totals and rank tables per run of
//! sibling items, so a column of n items costs O(n) instead of O(n²).
//!
//! Excel's rules, from Show different calculations in `PivotTable` value
//! fields
//! (<https://support.microsoft.com/en-us/office/show-different-calculations-in-pivottable-value-fields-014d2777-baaf-480b-a32b-98431f48bfec>)
//! and the cases its docs and the references on each test describe:
//!
//! - A calculation with a base field compares items of that field that share
//!   their parent and the other axis's item. Below the base field, it
//!   compares the items with the same keys under each base item ("each date
//!   is compared to the same date, in the previous region"). Above it (its
//!   totals) the cell is blank. A base field on neither axis gives `#N/A`
//!   in every cell, as does a base item that is not an item of the field.
//! - Difference From and % Difference From leave the base item's own cells
//!   blank; % Of shows them as 100%. `(previous)` of the first item and
//!   `(next)` of the last are the item itself.
//! - Difference From counts a cell without source rows as 0, on either side.
//!   For % Of and % Difference From, such a cell is `#NULL!` when its base
//!   item has a value, and a cell whose base item has no value is blank. A
//!   base item that lacks the cell's inner item gives a blank cell for every
//!   calculation (verified in Excel 16.0.20625).
//! - Running totals carry the total forward through items without values,
//!   and an error carries forward too.
//! - Ranks are dense: two items tied for first are both 1 and the next is 2.
//!
//! Sort by values orders the items of a field by one value field in the
//! Grand Total column or a selected column ("Sort data in a `PivotTable`",
//! <https://support.microsoft.com/en-us/office/sort-data-in-a-pivottable-or-pivotchart-e41f7107-b92d-44ef-861f-24430830450a>);
//! see [`compare_by_value`].

use std::cmp::Ordering;
use std::hash::Hash;

use rustc_hash::FxHashMap;

use super::cache::PivotCache;
use super::layout::lines::Siblings;
use crate::convert::{f64_from_usize, usize_from_u32};
use crate::eval::analysis::grouping::{key_part, KeyPart};
use crate::types::{FormulaError, Value};

/// The parent of the root and a group that is not on the axis have this id.
const NO_GROUP: u32 = u32::MAX;
/// Group 0 of each axis is the grand total.
const ROOT: u32 = 0;

/// The level is 1 for the outer field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BaseLevel {
    pub(crate) on_rows: bool,
    pub(crate) level: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BaseItem {
    Item(Value),
    /// The order is that of the output.
    Previous,
    /// The order is that of the output.
    Next,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BaseRef {
    pub(crate) base: Option<BaseLevel>,
    pub(crate) item: BaseItem,
}

/// Calculations with a base field hold `None` when that field is on neither axis.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ShowAs {
    Normal,
    PercentOfTotal,
    PercentOfColumn,
    PercentOfRow,
    Percent(BaseRef),
    PercentOfParentRow,
    PercentOfParentColumn,
    PercentOfParent(Option<BaseLevel>),
    Difference(BaseRef),
    PercentDifference(BaseRef),
    RunningTotal(Option<BaseLevel>),
    PercentOfRunningTotal(Option<BaseLevel>),
    RankAscending(Option<BaseLevel>),
    RankDescending(Option<BaseLevel>),
    Index,
}

impl ShowAs {
    /// The codes are the `showDataAs` values of ECMA-376 and then of Excel 2010, in order: 0
    /// normal, 1 Difference From, 2 % Of, 3 % Difference From, 4 Running Total In, 5 % of Row
    /// Total, 6 % of Column Total, 7 % of Grand Total, 8 Index, 9 % of Parent Row Total, 10 % of
    /// Parent Column Total, 11 % of Parent Total, 12 % Running Total In, 13 Rank Smallest to
    /// Largest, 14 Rank Largest to Smallest.
    pub(crate) fn from_code(code: u32, base: Option<BaseLevel>, item: BaseItem) -> Option<Self> {
        const CALCULATIONS: u32 = 15;
        if code >= CALCULATIONS {
            return None;
        }
        let base_ref = || BaseRef { base, item };
        Some(match code {
            0 => Self::Normal,
            1 => Self::Difference(base_ref()),
            2 => Self::Percent(base_ref()),
            3 => Self::PercentDifference(base_ref()),
            4 => Self::RunningTotal(base),
            5 => Self::PercentOfRow,
            6 => Self::PercentOfColumn,
            7 => Self::PercentOfTotal,
            8 => Self::Index,
            9 => Self::PercentOfParentRow,
            10 => Self::PercentOfParentColumn,
            11 => Self::PercentOfParent(base),
            12 => Self::PercentOfRunningTotal(base),
            13 => Self::RankAscending(base),
            _ => Self::RankDescending(base),
        })
    }
}

/// A child is found by its parent and its key.
type ChildByKey = FxHashMap<(u32, KeyPart), u32>;

#[derive(Debug, Default)]
pub(crate) struct ShowAsAxis {
    parents: Vec<u32>,
    depths: Vec<u32>,
    /// This is each group's index among its parent's children.
    positions: Vec<u32>,
    /// The children of group `g` are `children[child_starts[g]..child_starts[g + 1]]`.
    child_starts: Vec<u32>,
    children: Vec<u32>,
    parts: Vec<Option<KeyPart>>,
    by_key: ChildByKey,
}

impl ShowAsAxis {
    /// `groups` has every group but the root as `(group, parent, depth, key)`, siblings in output
    /// order. Group ids are below `count`.
    pub(crate) fn new<'a>(
        count: usize,
        groups: impl IntoIterator<Item = (u32, u32, u32, &'a Value)>,
    ) -> Self {
        let mut axis = Self {
            parents: vec![NO_GROUP; count],
            depths: vec![0; count],
            positions: vec![0; count],
            child_starts: vec![0; count + 1],
            parts: vec![None; count],
            ..Self::default()
        };
        let mut order = Vec::new();
        for (group, parent, depth, key) in groups {
            let (index, parent_index) = (usize_from_u32(group), usize_from_u32(parent));
            axis.parents[index] = parent;
            axis.depths[index] = depth;
            axis.child_starts[parent_index + 1] += 1;
            if let Ok(part) = key_part(key) {
                axis.by_key.insert((parent, part.clone()), group);
                axis.parts[index] = Some(part);
            }
            order.push(group);
        }
        for index in 1..axis.child_starts.len() {
            axis.child_starts[index] += axis.child_starts[index - 1];
        }
        let mut next = axis.child_starts.clone();
        axis.children = vec![0; order.len()];
        for group in order {
            let parent = usize_from_u32(axis.parents[usize_from_u32(group)]);
            let slot = next[parent];
            axis.positions[usize_from_u32(group)] = slot - axis.child_starts[parent];
            axis.children[usize_from_u32(slot)] = group;
            next[parent] += 1;
        }
        axis
    }

    fn parent(&self, group: u32) -> u32 {
        self.parents
            .get(usize_from_u32(group))
            .copied()
            .unwrap_or(NO_GROUP)
    }

    fn depth(&self, group: u32) -> u32 {
        self.depths
            .get(usize_from_u32(group))
            .copied()
            .unwrap_or_default()
    }

    fn ancestor(&self, mut group: u32, depth: u32) -> u32 {
        while self.depth(group) > depth {
            group = self.parent(group);
        }
        group
    }

    fn children(&self, group: u32) -> &[u32] {
        let index = usize_from_u32(group);
        match (
            self.child_starts.get(index),
            self.child_starts.get(index + 1),
        ) {
            (Some(&start), Some(&end)) => {
                &self.children[usize_from_u32(start)..usize_from_u32(end)]
            }
            _ => &[],
        }
    }

    fn path_below(&self, group: u32, depth: u32, path: &mut Vec<KeyPart>) -> Option<()> {
        path.clear();
        let mut current = group;
        while self.depth(current) > depth {
            path.push(self.parts.get(usize_from_u32(current))?.clone()?);
            current = self.parent(current);
        }
        path.reverse();
        Some(())
    }

    fn descend(&self, start: u32, path: &[KeyPart]) -> Option<u32> {
        path.iter().try_fold(start, |group, part| {
            self.by_key.get(&(group, part.clone())).copied()
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RunKey {
    base: (bool, u32),
    parent: u32,
    other: u32,
    path: Vec<KeyPart>,
}

#[derive(Debug)]
struct Run {
    /// The total is blank before the first value.
    running: Vec<Value>,
    /// The numbers are distinct and ascending.
    ranked: Vec<f64>,
}

impl Run {
    /// `own` is the aggregate of the sibling at `position`.
    fn view(&self, view: RunView, position: usize, own: &Value) -> Value {
        let running = || self.running.get(position).cloned().unwrap_or(Value::Blank);
        match view {
            RunView::Running => running(),
            RunView::PercentOfRunning => {
                ratio(&running(), self.running.last().unwrap_or(&Value::Blank))
            }
            RunView::RankAscending | RunView::RankDescending => {
                let Value::Number(number) = own else {
                    return own.clone();
                };
                let below = self.ranked.partition_point(|&ranked| ranked < *number);
                let rank = if matches!(view, RunView::RankAscending) {
                    below + 1
                } else {
                    self.ranked.len() - below
                };
                Value::Number(f64_from_usize(rank))
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Comparison {
    Percent,
    Difference,
    PercentDifference,
}

#[derive(Clone, Copy, Debug)]
enum RunView {
    Running,
    PercentOfRunning,
    RankAscending,
    RankDescending,
}

/// `value(row, column)` is the field's aggregate over a pair of row and column groups, blank when
/// the pair has no source rows.
#[derive(Debug)]
pub(crate) struct ShowAsGrid<'a, F> {
    rows: &'a ShowAsAxis,
    columns: &'a ShowAsAxis,
    value: F,
    runs: FxHashMap<RunKey, Run>,
    path: Vec<KeyPart>,
}

#[derive(Clone, Copy, Debug)]
struct Along {
    base: BaseLevel,
    group: u32,
    other: u32,
}

impl<'a, F: Fn(u32, u32) -> Value> ShowAsGrid<'a, F> {
    pub(crate) fn new(rows: &'a ShowAsAxis, columns: &'a ShowAsAxis, value: F) -> Self {
        Self {
            rows,
            columns,
            value,
            runs: FxHashMap::default(),
            path: Vec::new(),
        }
    }

    pub(crate) fn cell(&mut self, show: &ShowAs, row: u32, column: u32) -> Value {
        let own = (self.value)(row, column);
        match show {
            ShowAs::Normal => own,
            ShowAs::PercentOfTotal => ratio(&own, &(self.value)(ROOT, ROOT)),
            ShowAs::PercentOfColumn => ratio(&own, &(self.value)(ROOT, column)),
            ShowAs::PercentOfRow => ratio(&own, &(self.value)(row, ROOT)),
            ShowAs::PercentOfParentRow => {
                let parent = match self.rows.parent(row) {
                    NO_GROUP => row,
                    parent => parent,
                };
                ratio(&own, &(self.value)(parent, column))
            }
            ShowAs::PercentOfParentColumn => {
                let parent = match self.columns.parent(column) {
                    NO_GROUP => column,
                    parent => parent,
                };
                ratio(&own, &(self.value)(row, parent))
            }
            ShowAs::Index => self.index(&own, row, column),
            ShowAs::PercentOfParent(base) => self.with_base(*base, row, column, |grid, along| {
                let axis = grid.axis(along.base);
                let item = axis.ancestor(along.group, along.base.level);
                ratio(&own, &grid.value_along(along, item))
            }),
            ShowAs::Percent(base) => self.compare_to_item(Comparison::Percent, base, row, column),
            ShowAs::Difference(base) => {
                self.compare_to_item(Comparison::Difference, base, row, column)
            }
            ShowAs::PercentDifference(base) => {
                self.compare_to_item(Comparison::PercentDifference, base, row, column)
            }
            ShowAs::RunningTotal(base) => self.from_run(RunView::Running, *base, row, column),
            ShowAs::PercentOfRunningTotal(base) => {
                self.from_run(RunView::PercentOfRunning, *base, row, column)
            }
            ShowAs::RankAscending(base) => {
                self.from_run(RunView::RankAscending, *base, row, column)
            }
            ShowAs::RankDescending(base) => {
                self.from_run(RunView::RankDescending, *base, row, column)
            }
        }
    }

    /// Excel's Index is ((cell) × (grand total)) / ((row total) × (column total)).
    fn index(&self, own: &Value, row: u32, column: u32) -> Value {
        let numbers = [
            own.clone(),
            (self.value)(ROOT, ROOT),
            (self.value)(row, ROOT),
            (self.value)(ROOT, column),
        ];
        match numbers {
            [Value::Number(cell), Value::Number(grand), Value::Number(row_total), Value::Number(column_total)] =>
            {
                let divisor = row_total * column_total;
                if divisor == 0.0 {
                    Value::Error(FormulaError::DivZero)
                } else {
                    Value::number(cell * grand / divisor)
                }
            }
            [first, ..] if !matches!(first, Value::Number(_)) => first,
            [_, rest @ ..] => rest
                .into_iter()
                .find(|value| matches!(value, Value::Error(_)))
                .unwrap_or(Value::Blank),
        }
    }

    /// The result is `#N/A` when the base field is on neither axis, and blank above its level.
    fn with_base(
        &mut self,
        base: Option<BaseLevel>,
        row: u32,
        column: u32,
        compute: impl FnOnce(&mut Self, Along) -> Value,
    ) -> Value {
        let Some(level) = base else {
            return Value::Error(FormulaError::Na);
        };
        let (group, other) = if level.on_rows {
            (row, column)
        } else {
            (column, row)
        };
        if self.axis(level).depth(group) < level.level {
            return Value::Blank;
        }
        let along = Along {
            base: level,
            group,
            other,
        };
        compute(self, along)
    }

    const fn axis(&self, base: BaseLevel) -> &'a ShowAsAxis {
        if base.on_rows {
            self.rows
        } else {
            self.columns
        }
    }

    fn value_along(&self, along: Along, group: u32) -> Value {
        if along.base.on_rows {
            (self.value)(group, along.other)
        } else {
            (self.value)(along.other, group)
        }
    }

    fn compare_to_item(
        &mut self,
        comparison: Comparison,
        base: &BaseRef,
        row: u32,
        column: u32,
    ) -> Value {
        let own = (self.value)(row, column);
        self.with_base(base.base, row, column, |grid, along| {
            let Some(base_item) = grid.base_item(&base.item, along) else {
                return Value::Error(FormulaError::Na);
            };
            let axis = grid.axis(along.base);
            if base_item == axis.ancestor(along.group, along.base.level) {
                return match (comparison, &own) {
                    (Comparison::Percent, Value::Number(_)) => Value::Number(1.0),
                    (Comparison::Percent, _) => own,
                    (Comparison::Difference | Comparison::PercentDifference, _) => Value::Blank,
                };
            }
            // A base item without the cell's inner item gives a blank cell, whatever the
            // calculation (verified in Excel 16.0.20625).
            axis.path_below(along.group, along.base.level, &mut grid.path)
                .and_then(|()| axis.descend(base_item, &grid.path))
                .map_or(Value::Blank, |group| {
                    compared(comparison, &own, &grid.value_along(along, group))
                })
        })
    }

    fn base_item(&self, item: &BaseItem, along: Along) -> Option<u32> {
        let axis = self.axis(along.base);
        let anchor = axis.ancestor(along.group, along.base.level);
        let parent = axis.parent(anchor);
        let siblings = axis.children(parent);
        let position = usize_from_u32(*axis.positions.get(usize_from_u32(anchor))?);
        match item {
            BaseItem::Item(key) => {
                let part = key_part(key).ok()?;
                axis.by_key.get(&(parent, part)).copied()
            }
            BaseItem::Previous => siblings.get(position.saturating_sub(1)).copied(),
            BaseItem::Next => siblings
                .get(position + 1)
                .or_else(|| siblings.get(position))
                .copied(),
        }
    }

    fn from_run(&mut self, view: RunView, base: Option<BaseLevel>, row: u32, column: u32) -> Value {
        let own = (self.value)(row, column);
        self.with_base(base, row, column, |grid, along| {
            let axis = grid.axis(along.base);
            let anchor = axis.ancestor(along.group, along.base.level);
            let mut path = Vec::new();
            if axis
                .path_below(along.group, along.base.level, &mut path)
                .is_none()
            {
                return Value::Blank;
            }
            let key = RunKey {
                base: (along.base.on_rows, along.base.level),
                parent: axis.parent(anchor),
                other: along.other,
                path,
            };
            if !grid.runs.contains_key(&key) {
                let run = grid.run(along, &key);
                grid.runs.insert(key.clone(), run);
            }
            let position = axis
                .positions
                .get(usize_from_u32(anchor))
                .copied()
                .unwrap_or_default();
            grid.runs.get(&key).map_or(Value::Blank, |run| {
                run.view(view, usize_from_u32(position), &own)
            })
        })
    }

    fn run(&self, along: Along, key: &RunKey) -> Run {
        let axis = self.axis(along.base);
        let mut running = Vec::new();
        let mut ranked = Vec::new();
        let mut total = Value::Blank;
        for &sibling in axis.children(key.parent) {
            let value = axis
                .descend(sibling, &key.path)
                .map_or(Value::Blank, |group| self.value_along(along, group));
            total = match (total, value) {
                (error @ Value::Error(_), _) | (_, error @ Value::Error(_)) => error,
                (Value::Number(sum), Value::Number(number)) => {
                    ranked.push(number);
                    Value::number(sum + number)
                }
                (_, Value::Number(number)) => {
                    ranked.push(number);
                    Value::Number(number)
                }
                (kept, _) => kept,
            };
            running.push(total.clone());
        }
        // The ranked numbers are deduplicated, so their tie order never shows.
        ranked.sort_unstable_by(f64::total_cmp);
        ranked.dedup();
        Run { running, ranked }
    }
}

/// Difference From takes a blank on either side as 0; the percentages are blank when the base has
/// no value and `#NULL!` when only the base has one.
fn compared(comparison: Comparison, own: &Value, base: &Value) -> Value {
    let percent_difference = match comparison {
        Comparison::Difference => return difference(own, base),
        Comparison::PercentDifference => true,
        Comparison::Percent => false,
    };
    match (own, base) {
        (_, Value::Blank) => Value::Blank,
        (Value::Blank, _) => Value::Error(FormulaError::Null),
        (Value::Number(cell), Value::Number(base_number)) if percent_difference => {
            ratio(&Value::Number(cell - base_number), base)
        }
        (Value::Number(_), Value::Number(_)) => ratio(own, base),
        (Value::Number(_), other) | (other, _) => other.clone(),
    }
}

/// A blank on either side counts as 0, and the first error or text is the result.
fn difference(own: &Value, base: &Value) -> Value {
    let as_number = |value: &Value| match value {
        Value::Blank => Ok(0.0),
        Value::Number(number) => Ok(*number),
        Value::Text(_) | Value::Bool(_) | Value::Error(_) => Err(value.clone()),
    };
    match (as_number(own), as_number(base)) {
        (Ok(cell), Ok(base_number)) => Value::number(cell - base_number),
        (Err(other), _) | (Ok(_), Err(other)) => other,
    }
}

/// The result is blank or an error when either side is, and `#DIV/0!` for a zero denominator.
fn ratio(numerator: &Value, denominator: &Value) -> Value {
    match (numerator, denominator) {
        (Value::Number(_), Value::Number(divisor)) if *divisor == 0.0 => {
            Value::Error(FormulaError::DivZero)
        }
        (Value::Number(dividend), Value::Number(divisor)) => Value::number(dividend / divisor),
        (Value::Number(_), Value::Error(error)) => Value::Error(*error),
        (Value::Number(_), _) => Value::Blank,
        (other, _) => other.clone(),
    }
}

/// Numbers come first in the direction, then errors, then items without a value, which stay last as
/// blank cells do in any sort. Equal values compare equal, so a stable sort keeps the label order
/// between them.
pub(crate) fn compare_by_value(left: &Value, right: &Value, descending: bool) -> Ordering {
    const fn place(value: &Value) -> u8 {
        match value {
            Value::Number(_) => 0,
            Value::Text(_) | Value::Bool(_) | Value::Error(_) => 1,
            Value::Blank => 2,
        }
    }
    match (left, right) {
        (Value::Number(first), Value::Number(second)) if descending => second.total_cmp(first),
        (Value::Number(first), Value::Number(second)) => first.total_cmp(second),
        _ => place(left).cmp(&place(right)),
    }
}

impl PivotCache {
    /// The cells are for the `rows` and `columns` groups in output order (see
    /// [`PivotLayout::shown`]). The list is empty when every slot shows its aggregates.
    pub(super) fn shown_values(
        &self,
        rows: &[u32],
        columns: &[u32],
        siblings: [&Siblings; 2],
    ) -> Vec<Vec<Value>> {
        if self.outputs.iter().all(|value| value.show_as.is_none()) {
            return Vec::new();
        }

        let row_axis = self.show_as_axis(true, siblings[0]);
        let col_axis = self.show_as_axis(false, siblings[1]);
        (0..self.outputs.len())
            .map(|slot| {
                let Some(show) = self.outputs[slot].show_as.as_deref() else {
                    return Vec::new();
                };
                let mut grid = ShowAsGrid::new(&row_axis, &col_axis, |row, column| {
                    self.slot_value(slot, (row, column))
                });
                let mut cells = Vec::with_capacity(rows.len() * columns.len());
                let positions = rows
                    .iter()
                    .flat_map(|&row| columns.iter().map(move |&column| (row, column)));
                cells.extend(positions.map(|(row, column)| grid.cell(show, row, column)));
                cells
            })
            .collect()
    }

    /// Lists every group of the layout in its order, keyed by its item as the output shows it, so a
    /// base item names a grouped field's item by text.
    fn show_as_axis(&self, on_rows: bool, siblings: &Siblings) -> ShowAsAxis {
        let axis = self.axis(on_rows);
        let groups: Vec<_> = siblings
            .groups
            .iter()
            .map(|&group| {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::u32_from_usize;

    /// An item's keys, outer first.
    type Path = &'static [&'static str];
    /// A cell by its row path and column path.
    type CellAt = (Path, Path);
    /// A leaf cell and its aggregate.
    type Leaf = (Path, Path, f64);

    /// Each pair of a prefix of `row` and a prefix of `column`, the empty
    /// prefixes included.
    fn prefix_pairs(row: Path, column: Path) -> impl Iterator<Item = (Path, Path)> {
        (0..=row.len()).flat_map(move |row_depth| {
            (0..=column.len()).map(move |col_depth| (&row[..row_depth], &column[..col_depth]))
        })
    }

    /// Group ids by path.
    type Ids = FxHashMap<Vec<&'static str>, u32>;
    /// Aggregates by row and column group.
    type Aggregates = FxHashMap<(u32, u32), Value>;

    /// A pivot's axes and aggregates, written as nested items.
    struct Pivot {
        rows: ShowAsAxis,
        columns: ShowAsAxis,
        values: Aggregates,
        row_ids: Ids,
        col_ids: Ids,
    }

    /// The axis of `paths` (parents before children) and each path's group
    /// id.
    fn axis(paths: &[Path]) -> (ShowAsAxis, Ids) {
        let mut ids = Ids::default();
        ids.insert(Vec::new(), ROOT);
        let mut entries = Vec::new();
        for path in paths {
            let id = u32_from_usize(ids.len());
            ids.insert(path.to_vec(), id);
            let parent = ids[&path[..path.len() - 1].to_vec()];
            entries.push((
                id,
                parent,
                u32_from_usize(path.len()),
                Value::text(*path.last().unwrap()),
            ));
        }
        let axis = ShowAsAxis::new(
            ids.len(),
            entries
                .iter()
                .map(|(id, parent, depth, key)| (*id, *parent, *depth, key)),
        );
        (axis, ids)
    }

    impl Pivot {
        /// `cells` are leaf aggregates; the totals are their sums, as a SUM
        /// field's are.
        fn new(row_paths: &[Path], col_paths: &[Path], cells: &[Leaf]) -> Self {
            let (rows, row_ids) = axis(row_paths);
            let (columns, col_ids) = axis(col_paths);
            let mut values = Aggregates::default();
            // Each leaf adds to every total above it on both axes.
            let contributions = cells.iter().flat_map(|&(row, column, number)| {
                prefix_pairs(row, column).map(move |paths| (paths, number))
            });
            for ((row_path, col_path), number) in contributions {
                let pair = (row_ids[row_path], col_ids[col_path]);
                let sum = match values.get(&pair) {
                    Some(Value::Number(sum)) => sum + number,
                    _ => number,
                };
                values.insert(pair, Value::Number(sum));
            }
            Self {
                rows,
                columns,
                values,
                row_ids,
                col_ids,
            }
        }

        fn show(&self, show: &ShowAs, cells: &[CellAt]) -> Vec<Value> {
            let mut grid = ShowAsGrid::new(&self.rows, &self.columns, |row, column| {
                self.values
                    .get(&(row, column))
                    .cloned()
                    .unwrap_or(Value::Blank)
            });
            cells
                .iter()
                .map(|(row, column)| grid.cell(show, self.row_ids[*row], self.col_ids[*column]))
                .collect()
        }
    }

    fn rounded(values: Vec<Value>) -> Vec<Value> {
        values
            .into_iter()
            .map(|value| match value {
                Value::Number(number) => Value::Number((number * 10_000.0).round() / 10_000.0),
                other @ (Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_)) => other,
            })
            .collect()
    }

    const ROWS: BaseLevel = BaseLevel {
        on_rows: true,
        level: 1,
    };

    #[test]
    fn index_weighs_a_cell_by_its_row_and_column_totals() {
        // Bill Jelen, Microsoft Excel Pivot Table Data Crunching, figure
        // 3-33: Georgia grows 180 of the 285 peaches and 210 of all 847
        // fruit, so its peaches index at (180 / 210) / (285 / 847) = 2.55.
        let pivot = Pivot::new(
            &[&["Georgia"], &["Other"]],
            &[&["Peach"], &["Apple"]],
            &[
                (&["Georgia"], &["Peach"], 180.0),
                (&["Georgia"], &["Apple"], 30.0),
                (&["Other"], &["Peach"], 105.0),
                (&["Other"], &["Apple"], 532.0),
            ],
        );
        let index = pivot.show(&ShowAs::Index, &[(&["Georgia"], &["Peach"])]);
        assert_eq!(rounded(index), [Value::Number(2.5474)]);
    }

    #[test]
    fn totals_and_parents_divide_by_the_matching_total() {
        // Data Crunching figure 3-32: Chicago's 184,425 is 10.59% of the
        // Midwest's 1,741,424, and the Midwest row compares to the grand
        // total, which is 100%.
        let pivot = Pivot::new(
            &[
                &["Midwest"],
                &["Midwest", "Chicago"],
                &["Midwest", "Other"],
                &["West"],
            ],
            &[],
            &[
                (&["Midwest", "Chicago"], &[], 184_425.0),
                (&["Midwest", "Other"], &[], 1_556_999.0),
                (&["West"], &[], 1_741_424.0),
            ],
        );
        let cells: &[CellAt] = &[
            (&["Midwest", "Chicago"], &[]),
            (&["Midwest"], &[]),
            (&[], &[]),
        ];
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfParentRow, cells)),
            [
                Value::Number(0.1059),
                Value::Number(0.5),
                Value::Number(1.0)
            ]
        );
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfTotal, cells)),
            [Value::Number(0.053), Value::Number(0.5), Value::Number(1.0)]
        );
        // % of Parent Total with Region as base field divides the cities by
        // their region; the grand total, above the base field, is blank.
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfParent(Some(ROWS)), cells)),
            [Value::Number(0.1059), Value::Number(1.0), Value::Blank]
        );
    }

    /// Contextures, Pivot Table Show Difference: dates down, regions across,
    /// and no East sales on Feb 20. The expected values are Excel 16.0.20625's.
    fn weekly() -> Pivot {
        Pivot::new(
            &[&["Jan 15"], &["Jan 29"], &["Feb 20"], &["Feb 28"]],
            &[&["East"], &["West"]],
            &[
                (&["Jan 15"], &["East"], 10.0),
                (&["Jan 15"], &["West"], 20.0),
                (&["Jan 29"], &["East"], 15.0),
                (&["Jan 29"], &["West"], 10.0),
                (&["Feb 20"], &["West"], 30.0),
                (&["Feb 28"], &["East"], 5.0),
                (&["Feb 28"], &["West"], 15.0),
            ],
        )
    }

    fn east_column() -> Vec<CellAt> {
        vec![
            (&["Jan 15"], &["East"]),
            (&["Jan 29"], &["East"]),
            (&["Feb 20"], &["East"]),
            (&["Feb 28"], &["East"]),
            (&[], &["East"]),
        ]
    }

    #[test]
    fn difference_from_previous_follows_excel() {
        // The first date and the grand total row are blank. Difference From
        // counts Feb 20's missing East sales as 0, on both sides; % Difference
        // From gives #NULL! for Feb 20 and leaves Feb 28 after it blank.
        let previous = BaseRef {
            base: Some(ROWS),
            item: BaseItem::Previous,
        };
        let pivot = weekly();
        assert_eq!(
            pivot.show(&ShowAs::Difference(previous.clone()), &east_column()),
            [
                Value::Blank,
                Value::Number(5.0),
                Value::Number(-15.0),
                Value::Number(5.0),
                Value::Blank
            ]
        );
        assert_eq!(
            pivot.show(&ShowAs::PercentDifference(previous.clone()), &east_column()),
            [
                Value::Blank,
                Value::Number(0.5),
                Value::Error(FormulaError::Null),
                Value::Blank,
                Value::Blank
            ]
        );
        // % Of shows the first item, its own base, as 100%.
        assert_eq!(
            pivot.show(&ShowAs::Percent(previous), &east_column())[..2],
            [Value::Number(1.0), Value::Number(1.5)]
        );
        // (next) mirrors it: the last item is its own base.
        let next = BaseRef {
            base: Some(ROWS),
            item: BaseItem::Next,
        };
        assert_eq!(
            pivot.show(&ShowAs::Difference(next), &east_column()),
            [
                Value::Number(-5.0),
                Value::Number(15.0),
                Value::Number(-5.0),
                Value::Blank,
                Value::Blank
            ]
        );
    }

    #[test]
    fn a_base_item_or_field_the_layout_lacks_is_na() {
        // Contextures: "If you select a base field that isn't in the row or
        // column area, all the results will show an #N/A error."
        let pivot = weekly();
        let missing_item = BaseRef {
            base: Some(ROWS),
            item: BaseItem::Item(Value::text("Mar 1")),
        };
        let cells: &[CellAt] = &[(&["Jan 15"], &["East"])];
        assert_eq!(
            pivot.show(&ShowAs::Percent(missing_item), cells),
            [Value::Error(FormulaError::Na)]
        );
        assert_eq!(
            pivot.show(&ShowAs::RunningTotal(None), cells),
            [Value::Error(FormulaError::Na)]
        );
    }

    #[test]
    fn running_totals_carry_through_empty_items() {
        // Excel's running total carries the accumulated value forward
        // through a period without values; % Running Total In divides by the
        // last running total.
        let pivot = weekly();
        assert_eq!(
            pivot.show(&ShowAs::RunningTotal(Some(ROWS)), &east_column()),
            [
                Value::Number(10.0),
                Value::Number(25.0),
                Value::Number(25.0),
                Value::Number(30.0),
                Value::Blank
            ]
        );
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfRunningTotal(Some(ROWS)), &east_column())),
            [
                Value::Number(0.3333),
                Value::Number(0.8333),
                Value::Number(0.8333),
                Value::Number(1.0),
                Value::Blank
            ]
        );
    }

    #[test]
    fn ranks_give_ties_one_rank_and_continue_densely() {
        // Data Crunching: "if the top two markets have a tie, they are both
        // assigned a rank of 1, and the third market is assigned a rank of 2."
        let pivot = Pivot::new(
            &[&["A"], &["B"], &["C"]],
            &[],
            &[(&["A"], &[], 9.0), (&["B"], &[], 9.0), (&["C"], &[], 4.0)],
        );
        let cells: &[CellAt] = &[(&["A"], &[]), (&["B"], &[]), (&["C"], &[]), (&[], &[])];
        assert_eq!(
            pivot.show(&ShowAs::RankDescending(Some(ROWS)), cells),
            [
                Value::Number(1.0),
                Value::Number(1.0),
                Value::Number(2.0),
                Value::Blank
            ]
        );
        assert_eq!(
            pivot.show(&ShowAs::RankAscending(Some(ROWS)), cells),
            [
                Value::Number(2.0),
                Value::Number(2.0),
                Value::Number(1.0),
                Value::Blank
            ]
        );
    }

    #[test]
    fn an_outer_base_field_compares_the_same_inner_item() {
        // Contextures: with Region outer and Date inner and Region as the
        // base field, "each date is compared to the same date, in the
        // previous region".
        let pivot = Pivot::new(
            &[
                &["East"],
                &["East", "Jan"],
                &["East", "Feb"],
                &["West"],
                &["West", "Feb"],
                &["West", "Mar"],
            ],
            &[],
            &[
                (&["East", "Jan"], &[], 4.0),
                (&["East", "Feb"], &[], 6.0),
                (&["West", "Feb"], &[], 9.0),
                (&["West", "Mar"], &[], 1.0),
            ],
        );
        let previous = ShowAs::Difference(BaseRef {
            base: Some(ROWS),
            item: BaseItem::Previous,
        });
        let cells: &[CellAt] = &[
            (&["West", "Feb"], &[]),
            (&["West", "Mar"], &[]),
            (&["West"], &[]),
        ];
        assert_eq!(
            pivot.show(&previous, cells),
            [Value::Number(3.0), Value::Blank, Value::Number(0.0)]
        );
    }

    #[test]
    fn row_and_column_totals_divide_by_their_own_total() {
        let pivot = weekly();
        let cells: &[CellAt] = &[(&["Jan 15"], &["East"])];
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfRow, cells)),
            [Value::Number(0.3333)]
        );
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfColumn, cells)),
            [Value::Number(0.3333)]
        );
        // One column field: the parent column is the row's Grand Total.
        assert_eq!(
            rounded(pivot.show(&ShowAs::PercentOfParentColumn, cells)),
            [Value::Number(0.3333)]
        );
        assert_eq!(pivot.show(&ShowAs::Normal, cells), [Value::Number(10.0)]);
    }

    #[test]
    fn sorting_by_value_keeps_empty_items_last() {
        let mut items = vec![
            Value::Blank,
            Value::Number(5.0),
            Value::Error(FormulaError::DivZero),
            Value::Number(-2.0),
            Value::Number(9.0),
        ];
        items.sort_by(|left, right| compare_by_value(left, right, true));
        assert_eq!(
            items,
            [
                Value::Number(9.0),
                Value::Number(5.0),
                Value::Number(-2.0),
                Value::Error(FormulaError::DivZero),
                Value::Blank
            ]
        );
        items.sort_by(|left, right| compare_by_value(left, right, false));
        assert_eq!(
            items[..3],
            [Value::Number(-2.0), Value::Number(5.0), Value::Number(9.0)]
        );
        assert_eq!(items[4], Value::Blank);
    }
}
