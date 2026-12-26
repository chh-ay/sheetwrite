//! Cells that are pushed aside or pulled up, as Excel's Insert and Delete with Shift
//! cells do.

use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;
use sheetwrite_document::address::SheetArea;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::ChangeRefusal;
use sheetwrite_document::edit::MadeBy;
use sheetwrite_document::edit::MoveChange;
use sheetwrite_document::edit::MovePart;

use super::back_by;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::edits::cell_area::cell_at;
use crate::store::objects::ObjectMove;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn make_part_shift(
        &mut self,
        sheet_id: &SheetId,
        part: PartShift,
        made_by: MadeBy,
    ) -> Result<MovePart, ChangeRefusal> {
        let (LineShift::Insert(lines) | LineShift::Remove(lines)) = part.shift() else {
            return Err(ChangeRefusal::Fault("the kind of a shift"));
        };
        let axis = lines.axis();
        let across = Area::new(CellPos::A1, CellPos::A1).with_lines(part.across());
        let edited = across.with_lines(lines);
        let sheet = self.sheet_with(sheet_id, edited)?;
        let outside = || {
            ChangeRefusal::OutsideSheet(SheetArea {
                sheet_id: sheet_id.clone(),
                area: edited,
            })
        };

        self.make_room_for(sheet, part, across)?;
        let last = self.last_line(sheet, axis);
        let last_used = |first| {
            let left = Lines::between(axis, first, last)?;
            self.last_used_line(sheet, across.with_lines(left), axis)
        };
        // Whoever plans an insert refuses to push content off the sheet. Here it is
        // decided already, perhaps by someone who saw none there.
        let (moved, to, lost) = if matches!(part.shift(), LineShift::Insert(_)) {
            let first = lines.first();
            let end = last.checked_sub(lines.count()).ok_or_else(outside)?;
            // One blank line still takes the references to the cells after it along.
            let last_moved = last_used(first).unwrap_or(first).min(end);
            (
                Lines::between(axis, first, last_moved),
                lines.last() + 1,
                Lines::between(axis, end + 1, last),
            )
        } else {
            let first = lines.last() + 1;
            // At least as many as are removed, so that they cover them.
            let last_moved = last_used(first)
                .unwrap_or(first)
                .max(lines.last() + lines.count());
            (
                Lines::between(axis, first, last_moved.min(last)),
                lines.first(),
                Some(lines),
            )
        };
        let block = across.with_lines(moved.ok_or_else(outside)?);
        let landing = Lines::new(axis, to, 1).ok_or_else(outside)?;

        let edit = self
            .cell_move(
                sheet,
                block,
                sheet,
                across.with_lines(landing).first(),
                true,
            )
            .ok_or(ChangeRefusal::Fault("the cells of a push"))?;

        let lost_cells = lost.map(|gone| across.with_lines(gone));
        let mut back = back_by(MoveChange::Shift {
            sheet: sheet_id.clone(),
            shift: Shift::Part(part).reversed(),
        });
        if let Some(area) = lost_cells {
            let before = self.area_before(sheet_id, sheet, area)?;
            back.after.push(before.into());
        }
        let losses = self.losses_beside(&edit, &|on_sheet, at_row, at_column| {
            on_sheet == sheet
                && cell_at(at_row, at_column)
                    .zip(lost_cells)
                    .is_some_and(|(at, area)| area.contains(at))
        });
        back.after.extend(self.formulas_before(&losses)?);

        let last_cell = self
            .last_cell(sheet)
            .ok_or(ChangeRefusal::Fault("the last cell of a sheet"))?;
        let objects = ObjectMove::ShiftPart(part, last_cell);
        let status = self.make_cell_move(&edit, objects, made_by);
        self.finish_move(status, back)
    }

    /// Content that is pushed past the last stored line would be lost, and a delete needs
    /// lines that come up. A sheet that can't have more lines keeps those that it has.
    fn make_room_for(
        &mut self,
        sheet: SheetHandle,
        part: PartShift,
        across: Area,
    ) -> Result<(), ChangeRefusal> {
        if self.sheets[sheet].cells.is_datasource_paged() {
            return Ok(());
        }

        let axis = part.shift().axis();
        let needed = match part.shift() {
            LineShift::Insert(lines) => {
                let behind = Lines::between(axis, lines.first(), self.last_line(sheet, axis));
                let used = behind
                    .and_then(|left| self.last_used_line(sheet, across.with_lines(left), axis));
                used.unwrap_or(0).max(lines.last()) + lines.count()
            }
            LineShift::Remove(lines) => lines.last() + lines.count(),
            LineShift::Move(_) => return Ok(()),
        };
        let Some(room) = Lines::between(axis, 0, needed.min(axis.length() - 1)) else {
            return Ok(());
        };

        let end = across.with_lines(room).last();
        let at = (
            usize_from_u32(end.row.index()),
            usize_from_u32(end.col.index()),
        );
        self.grow_to_hold(sheet, at).map_err(ChangeRefusal::NoRoom)
    }

    fn last_line(&self, sheet: SheetHandle, axis: Axis) -> u32 {
        let cells = &self.sheets[sheet].cells;
        let count = match axis {
            Axis::Row => cells.row_count(),
            Axis::Column => cells.n_cols(),
        };
        u32_from_usize(count.max(1) - 1)
    }

    /// The last line with content or a style. Cells that aren't loaded can hold some.
    fn last_used_line(&self, sheet: SheetHandle, area: Area, axis: Axis) -> Option<u32> {
        let cells = &self.sheets[sheet].cells;
        let [rows, columns] = [Axis::Row, Axis::Column].map(|one| {
            let lines = area.lines(one);
            usize_from_u32(lines.first())..usize_from_u32(lines.last()) + 1
        });
        if !cells.range_fully_loaded(rows.start, columns.start, rows.end - 1, columns.end - 1) {
            return Some(area.lines(axis).last());
        }

        let mut used_columns = columns.rev().filter_map(|column| {
            let used = cells.used_cells(column, rows.clone());
            Some((column, used.last()?.0))
        });
        let last = match axis {
            Axis::Row => used_columns.map(|(_, row)| row).max(),
            Axis::Column => used_columns.next().map(|(column, _)| column),
        };
        last.map(u32_from_usize)
    }
}
