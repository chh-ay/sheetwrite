//! The cells that a list of edits has changed so far. A list can have thousands of
//! edits, and each asks whether an earlier one touched its cells, so nothing here
//! walks through the earlier ones.

use std::collections::BTreeMap;

use sheetwrite_base::{Area, Axis, Lines};

use crate::ids::SheetId;
use crate::sheet_area::SheetArea;

#[derive(Default)]
pub(super) struct ChangedCells {
    by_sheet: BTreeMap<SheetId, SheetCells>,
    /// Sorted in when someone asks, so a list of one edit pays nothing for it.
    not_sorted: Vec<SheetArea>,
}

/// Columns stand alone, in groups, and all together. An area is noted once for each
/// of the fewest that make up its columns.
#[derive(Default)]
struct SheetCells {
    columns: BTreeMap<ColumnGroup, GroupCells>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ColumnGroup {
    size: GroupSize,
    index: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum GroupSize {
    One,
    Group,
    All,
}

#[derive(Default)]
struct GroupCells {
    /// Rows that are changed in all columns of the group.
    whole: RowSet,
    /// Rows that are changed in some of its columns.
    partly: RowSet,
}

/// The last row of each run, by its first. Runs neither touch nor overlap.
#[derive(Default)]
struct RowSet(BTreeMap<u32, u32>);

impl ChangedCells {
    pub(super) fn is_empty(&self) -> bool {
        self.by_sheet.is_empty() && self.not_sorted.is_empty()
    }

    pub(super) fn clear(&mut self) {
        self.by_sheet.clear();
        self.not_sorted.clear();
    }

    pub(super) fn add(&mut self, cells: impl IntoIterator<Item = SheetArea>) {
        self.not_sorted.extend(cells);
    }

    pub(super) fn meet(&mut self, asked: &SheetArea) -> bool {
        for cells in self.not_sorted.drain(..) {
            let sheet = self.by_sheet.entry(cells.sheet_id).or_default();
            sheet.add(cells.area);
        }

        let sheet = self.by_sheet.get(&asked.sheet_id);
        sheet.is_some_and(|own| own.meet(asked.area))
    }
}

impl SheetCells {
    fn add(&mut self, area: Area) {
        let rows = area.lines(Axis::Row);
        GroupSize::All.groups_of(area.lines(Axis::Column), &mut |group, is_whole| {
            let cells = self.columns.entry(group).or_default();
            if is_whole {
                cells.whole.add(rows);
            } else {
                cells.partly.add(rows);
            }
            false
        });
    }

    fn meet(&self, area: Area) -> bool {
        let rows = area.lines(Axis::Row);
        GroupSize::All.groups_of(area.lines(Axis::Column), &mut |group, is_whole| {
            let own = self.columns.get(&group);
            own.is_some_and(|cells| cells.whole.meet(rows) || is_whole && cells.partly.meet(rows))
        })
    }
}

impl GroupSize {
    const fn column_count(self) -> u32 {
        match self {
            Self::One => 1,
            Self::Group => 128,
            Self::All => 128 * 128,
        }
    }

    const fn smaller(self) -> Option<Self> {
        match self {
            Self::One => None,
            Self::Group => Some(Self::One),
            Self::All => Some(Self::Group),
        }
    }

    /// Visits the groups of this size that have some of the columns, and says whether
    /// the columns make up the whole group. Those that are only partly taken are
    /// visited again in smaller groups. Stops, with `true`, when `visit` gives that.
    fn groups_of(self, columns: Lines, visit: &mut impl FnMut(ColumnGroup, bool) -> bool) -> bool {
        let count = self.column_count();
        (columns.first() / count..=columns.last() / count).any(|index| {
            let (first, last) = (index * count, index * count + count - 1);
            let is_whole = columns.first() <= first && last <= columns.last();
            if visit(ColumnGroup { size: self, index }, is_whole) {
                return true;
            }

            let of_group = Lines::new(Axis::Column, first, count);
            let inside = of_group.and_then(|group| group.intersection(columns));
            match (self.smaller(), inside) {
                (Some(smaller), Some(rest)) if !is_whole => smaller.groups_of(rest, visit),
                _ => false,
            }
        })
    }
}

impl RowSet {
    fn add(&mut self, rows: Lines) {
        let (mut first, mut last) = (rows.first(), rows.last());
        // Every run that is joined goes, so all of them together cost no more than
        // the runs that were added.
        while let Some((&start, &end)) = self.0.range(..=last.saturating_add(1)).next_back() {
            if end.saturating_add(1) < first {
                break;
            }
            self.0.remove(&start);
            first = first.min(start);
            last = last.max(end);
        }
        self.0.insert(first, last);
    }

    fn meet(&self, rows: Lines) -> bool {
        let before_end = self.0.range(..=rows.last()).next_back();
        before_end.is_some_and(|(_, &end)| rows.first() <= end)
    }
}

#[cfg(test)]
mod tests;
