//! What lines of mine bring back, once others have sorted the rows that it comes back into.

use std::borrow::Cow;

use sheetwrite_base::{Area, Axis, LineShift, Shift};

use crate::cell_block::builder::BlockError;
use crate::cell_block::{BlockCell, CellOffset};
use crate::change::edit_part::{InPlaceChange, MovePart};
use crate::change::passed_edits::brought_back_after;
use crate::change::row_sort::RowSort;
use crate::change::{CellChange, Change, MoveChange};
use crate::formula::FormulaReferences;
use crate::objects::for_each_area;

/// Whether something comes back with a column and isn't beside its own row. Only cells between
/// sorted ones go to their rows: a note or a rule doesn't, and neither does a column right
/// beside the sorted ones.
pub(super) fn comes_back_beside_other_rows(moving: &MovePart, earlier: &[Change]) -> bool {
    let MoveChange::Shift {
        sheet,
        shift: Shift::Lines(LineShift::Insert(inserted)),
    } = &moving.moved
    else {
        return false;
    };
    let sorts = earlier.iter().filter_map(|change| match change {
        Change::Move(MoveChange::Permute(sort)) if sort.sheet_id() == sheet => Some(sort),
        Change::Move(_) | Change::Cells(_) | Change::Document(_) => None,
    });
    let sorted: Vec<Area> = sorts.flat_map(RowSort::areas).collect();
    if sorted.is_empty() {
        return false;
    }

    let is_next_to = |rows: &&Area| {
        let columns = rows.lines(Axis::Column);
        let ends = [(columns, *inserted), (*inserted, columns)];
        inserted.axis() == Axis::Column
            && ends
                .iter()
                .any(|(one, next)| one.last() + 1 == next.first())
    };
    let sorted_beside: Vec<Area> = sorted.iter().filter(is_next_to).copied().collect();
    let own_cells = moving.after.iter().filter(|change| !change.is_repair());
    let mut is_beside = own_cells.filter_map(InPlaceChange::as_cells).any(|cells| {
        sorted_beside
            .iter()
            .any(|rows| has_content_in(cells, *rows))
    });
    let brought_back = moving.after.iter().filter_map(InPlaceChange::as_objects);
    for (_, object) in brought_back.flat_map(|changes| changes.objects.iter()) {
        let Some(own) = object else {
            continue;
        };
        for_each_area(own, &mut |area| {
            let comes_back = inserted.covers(area.lines(inserted.axis()));
            let holds_all = |rows: &Area| area.lines(Axis::Row).covers(rows.lines(Axis::Row));
            let mut met = sorted.iter().filter(|rows| rows.intersects(area));
            is_beside |= comes_back && met.any(|rows| !holds_all(rows));
        });
    }
    is_beside
}

/// Whether the change writes something into a row of `rows`.
fn has_content_in(change: &CellChange, rows: Area) -> bool {
    let CellChange::Block { cells, .. } = change else {
        return false;
    };
    let area = cells.area();
    let in_rows = rows.with_lines(area.lines(Axis::Column));
    let (Some(content), Some(met)) = (cells.block().content(), area.intersection(in_rows)) else {
        return false;
    };
    met.cells().any(|own| {
        let at = CellOffset {
            row: own.row.index() - area.first().row.index(),
            column: own.col.index() - area.first().col.index(),
        };
        !matches!(content.cell(at), None | Some(BlockCell::Blank))
    })
}

/// The same with each cell beside its own row again.
pub(super) fn behind_sorts<'c>(
    brought_back: &'c [InPlaceChange],
    earlier: &[Change],
    formulas: &dyn FormulaReferences,
) -> Result<Cow<'c, [InPlaceChange]>, BlockError> {
    let mut now = Cow::Borrowed(brought_back);
    for change in earlier {
        let Change::Move(MoveChange::Permute(sort)) = change else {
            continue;
        };
        let mut after = Vec::with_capacity(now.len());
        for own in now.iter() {
            let moved = own
                .as_cells()
                .map(|cells| brought_back_after(cells, sort, formulas));
            match moved.transpose()?.flatten() {
                Some(cells) => after.extend(cells.into_iter().map(InPlaceChange::from)),
                None => after.push(own.clone()),
            }
        }
        now = Cow::Owned(after);
    }
    Ok(now)
}
