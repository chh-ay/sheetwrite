//! Blocks of cells and the areas they go to.

use std::num::NonZeroU32;

use sheetwrite_base::{Area, Axis, CellPos, Col, LineShift, Lines, PartShift, Row, Shift};

use crate::cell_block::{BlockSize, CellOffset};

/// `None` when it goes past Excel's last row or column.
pub(crate) fn area_of_block(first: CellPos, size: BlockSize) -> Option<Area> {
    let last_row = first.row.index().checked_add(size.rows.get() - 1)?;
    let last_column = first.col.index().checked_add(size.columns.get() - 1)?;
    let last = CellPos {
        row: Row::new(last_row)?,
        col: Col::new(last_column)?,
    };

    Some(Area::new(first, last))
}

pub(crate) fn size_of(area: Area) -> BlockSize {
    let count = |axis: Axis| {
        let lines = area.lines(axis);
        NonZeroU32::MIN.saturating_add(lines.last() - lines.first())
    };

    BlockSize {
        rows: count(Axis::Row),
        columns: count(Axis::Column),
    }
}

pub(crate) const fn offset_in(area: Area, at: CellPos) -> CellOffset {
    CellOffset {
        row: at.row.index() - area.first().row.index(),
        column: at.col.index() - area.first().col.index(),
    }
}

/// Down each column, as the engine keeps its cells.
pub(crate) fn cells_of(area: Area) -> impl Iterator<Item = CellPos> {
    let columns = area.first().col.index()..=area.last().col.index();
    let rows = area.first().row.index()..=area.last().row.index();

    columns.filter_map(Col::new).flat_map(move |column| {
        rows.clone()
            .filter_map(Row::new)
            .map(move |row| CellPos { row, col: column })
    })
}

/// The cells that are pushed or pulled up, without those that leave the sheet.
pub(crate) fn cells_that_shift(whole_sheet: Area, part: PartShift) -> Option<Area> {
    let axis = part.shift().axis();
    let last = whole_sheet.lines(axis).last();
    let lines = match part.shift() {
        LineShift::Insert(lines) => {
            Lines::between(axis, lines.first(), last.checked_sub(lines.count())?)
        }
        LineShift::Remove(lines) => Lines::between(axis, lines.last() + 1, last),
        LineShift::Move(moved) => Some(moved.from()),
    }?;
    Some(whole_sheet.with_lines(lines).with_lines(part.across()))
}

/// The cells that go or are pushed, up to the end of the sheet.
pub(crate) fn cells_not_left_alone(whole_sheet: Area, part: PartShift) -> Option<Area> {
    let axis = part.shift().axis();
    let last = whole_sheet.lines(axis).last();
    let first = match part.shift() {
        LineShift::Insert(lines) | LineShift::Remove(lines) => lines.first(),
        LineShift::Move(moved) => moved.from().first().min(moved.landing().first()),
    };

    let lines = Lines::between(axis, first, last)?;
    Some(whole_sheet.with_lines(lines).with_lines(part.across()))
}

/// The cells of `sheet` that an insert pushes off its end. Whole lines leave behind Excel's
/// last one. A part of the lines leaves behind the last one of `sheet`, because a sheet with
/// a data source doesn't grow for it.
#[must_use]
pub fn cells_pushed_off(sheet: Area, shift: Shift) -> Option<Area> {
    let (inserted, end, across) = match shift {
        Shift::Lines(LineShift::Insert(lines)) => (lines, lines.axis().length() - 1, None),
        Shift::Part(part) => match part.shift() {
            LineShift::Insert(lines) => {
                let last = sheet.lines(lines.axis()).last();
                (lines, last, Some(part.across()))
            }
            LineShift::Remove(_) | LineShift::Move(_) => return None,
        },
        Shift::Lines(LineShift::Remove(_) | LineShift::Move(_)) | Shift::Cut(_) => return None,
    };

    let axis = inserted.axis();
    let first = (end + 1).saturating_sub(inserted.count());
    let lines = Lines::between(axis, first.max(inserted.first()), sheet.lines(axis).last())?;
    let area = sheet.with_lines(lines);
    Some(across.map_or(area, |part| area.with_lines(part)))
}

/// Each line from one edge of the sheet to the other.
pub(crate) fn cells_of_lines(lines: Lines) -> Option<Area> {
    let axis = lines.axis().other();
    let along = Lines::new(axis, 0, axis.length())?;
    Some(
        Area::new(CellPos::A1, CellPos::A1)
            .with_lines(lines)
            .with_lines(along),
    )
}
