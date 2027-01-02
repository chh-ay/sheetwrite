//! Which cells of a sheet come from a data source. All the others are known, blank ones too.

#[cfg(test)]
mod tests;

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};
use sheetwrite_document::AreaIndex;

use crate::convert::{u32_from_usize, usize_from_u32};

/// A cell that has come stays in here: its page may be dropped, and is then asked for again.
#[derive(Debug, Default)]
pub(in crate::cells) struct ToCome {
    areas: AreaIndex,
    extent: Extent,
}

/// Answers for a sheet without a source, and for one that has nothing else, without a search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Extent {
    #[default]
    Nothing,
    Some,
    WholeSheet,
}

impl ToCome {
    pub(super) fn whole_sheet() -> Self {
        Self::of(vec![whole_sheet()])
    }

    /// The areas may touch each other, and mustn't overlap.
    pub(super) fn of(areas: Vec<Area>) -> Self {
        let joined = joined(joined(areas, Axis::Row), Axis::Column);
        let extent = match joined.as_slice() {
            [] => Extent::Nothing,
            [only] if *only == whole_sheet() => Extent::WholeSheet,
            _ => Extent::Some,
        };

        Self {
            areas: joined.into_iter().collect(),
            extent,
        }
    }

    pub(in crate::cells) fn is_empty(&self) -> bool {
        self.extent == Extent::Nothing
    }

    pub(super) fn areas(&self) -> Vec<Area> {
        self.areas.all().collect()
    }

    /// An app may ask outside Excel's sheet, where a source has no end either.
    #[inline]
    pub(in crate::cells) fn contains(&self, row: usize, column: usize) -> bool {
        match self.extent {
            Extent::Nothing => false,
            Extent::WholeSheet => true,
            Extent::Some => cell_at(row, column)
                .is_some_and(|at| self.areas.meeting(Area::new(at, at)).next().is_some()),
        }
    }

    /// Whether one of the cells from `start` to before `end` comes from the source.
    pub(in crate::cells) fn meets(&self, start: (usize, usize), end: (usize, usize)) -> bool {
        if start.0 >= end.0 || start.1 >= end.1 {
            return false;
        }
        match self.extent {
            Extent::Nothing => false,
            Extent::WholeSheet => true,
            Extent::Some => cell_at(start.0, start.1)
                .zip(cell_at(end.0 - 1, end.1 - 1))
                .is_some_and(|(first, last)| {
                    self.areas.meeting(Area::new(first, last)).next().is_some()
                }),
        }
    }

    pub(super) fn is_whole_sheet(&self) -> bool {
        self.extent == Extent::WholeSheet
    }

    /// Whether every cell of `rows` in the column comes from the source.
    pub(super) fn covers(&self, column: usize, rows: std::ops::Range<usize>) -> bool {
        self.contains(rows.start, column) && self.same_until(rows.start, column) >= rows.end
    }

    /// The first row below that differs from this one: it comes from the source and this one
    /// doesn't, or the other way round.
    pub(super) fn same_until(&self, row: usize, column: usize) -> usize {
        let (Extent::Some, Some(at)) = (self.extent, cell_at(row, column)) else {
            return usize::MAX;
        };

        let Some(last_row) = Row::new(Axis::Row.length() - 1) else {
            return usize::MAX;
        };
        let below = Area::new(
            at,
            CellPos {
                row: last_row,
                col: at.col,
            },
        );
        let mut rows: Vec<Lines> = self
            .areas
            .meeting(below)
            .map(|area| area.lines(Axis::Row))
            .collect();
        rows.sort_unstable_by_key(|own| own.first());

        let is_inside = rows.first().is_some_and(|own| own.contains(at.row.index()));
        if !is_inside {
            return rows
                .first()
                .map_or(usize::MAX, |own| usize_from_u32(own.first()));
        }
        // Areas that touch each other continue one another.
        let mut end = at.row.index();
        for own in rows {
            if own.first() > end {
                break;
            }
            end = own.last() + 1;
        }
        usize_from_u32(end)
    }

    /// These cells aren't known any more.
    pub(super) fn add(&mut self, area: Area) {
        let mut areas = area.without_all(&self.areas());
        if !areas.is_empty() {
            areas.extend(self.areas.all());
            *self = Self::of(areas);
        }
    }
}

/// Joins areas that follow one another along `axis` and are equal across it. It goes through them
/// once, because a large cut can leave thousands.
fn joined(mut areas: Vec<Area>, axis: Axis) -> Vec<Area> {
    let across = |area: &Area| {
        let lines = area.lines(axis.other());
        (lines.first(), lines.last())
    };
    areas.sort_unstable_by_key(|area| (across(area), area.lines(axis).first()));

    let mut all: Vec<Area> = Vec::with_capacity(areas.len());
    for area in areas {
        match all.last_mut() {
            Some(before)
                if across(before) == across(&area)
                    && before.lines(axis).last() + 1 == area.lines(axis).first() =>
            {
                *before = before.around(area);
            }
            _ => all.push(area),
        }
    }
    all
}

fn whole_sheet() -> Area {
    let last = |axis: Axis| axis.length() - 1;
    let corner = Row::new(last(Axis::Row)).zip(Col::new(last(Axis::Column)));
    let end = corner.map_or(CellPos::A1, |(row, col)| CellPos { row, col });
    Area::new(CellPos::A1, end)
}

fn cell_at(row: usize, column: usize) -> Option<CellPos> {
    let is_near = row < usize_from_u32(Axis::Row.length());
    let row = is_near.then(|| Row::new(u32_from_usize(row))).flatten()?;
    let is_near = column < usize_from_u32(Axis::Column.length());
    let col = is_near
        .then(|| Col::new(u32_from_usize(column)))
        .flatten()?;
    Some(CellPos { row, col })
}
