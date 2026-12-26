//! Whether an edit or its undo opens cells that are closed. The workbook only takes [`Compared`]
//! changes, and only this module gives them, so nothing is made without asking.
//!
//! A lock can read cells on another sheet, and through other formulas. So what it says is
//! compared before and after, instead of looking for what it reads.

use sheetwrite_base::{Axis, Lines, Shift};

use crate::area_index::AreaIndex;
use crate::change::edit_part::EditPart;
use crate::change::{on_sheet, Change, ChangeRefusal, MoveChange};
use crate::edits::apply::Permissions;
use crate::edits::locks::allowed_change::{AllowedChange, AllowedUndo};
use crate::edits::locks::closed_cells::{
    closed_cells, closed_ranges, lock_references, reads_other_lines, Asked,
};
use crate::edits::problems::{change_problem, opened_cells_problem};
use crate::edits::workbook::{EditableWorkbook, EditedSheet, ProtectedWorkbook, UndoableWorkbook};
use crate::formula::EndFromCell;
use crate::ids::SheetId;
use crate::problem::Problem;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::undo_step::places_after;
use crate::undo_steps::others_cells::OthersCells;

/// What is made while the locks are compared.
#[derive(Debug)]
pub struct Compared<T>(T);

impl<T> Compared<T> {
    #[must_use]
    pub fn into_inner(self) -> T {
        self.0
    }
}

/// Makes the changes of one edit, or a part of them. When they are refused, they can be made all
/// the same, so the workbook has to be taken back.
pub(in crate::edits) fn make_changes(
    changes: Vec<AllowedChange>,
    workbook: &mut dyn EditableWorkbook,
    given: &Permissions,
) -> Result<(), Box<Problem>> {
    let asked = Asked::for_edit(given);
    let moves = changes.iter().filter_map(|allowed| match allowed.change() {
        Change::Move(moved) => Some(moved),
        Change::Cells(_) | Change::Document(_) => None,
    });
    let kept = CellsToKeepClosed::before(&moves.collect::<Vec<_>>(), workbook, &asked);

    let made = workbook.make(Compared(changes));
    made.map_err(|refusal| Box::new(change_problem(refusal)))?;
    let opened = kept.and_then(|cells| cells.opened(workbook, &asked));
    opened.map_or(Ok(()), |problem| Err(Box::new(problem)))
}

/// Makes a part of an undo, and says when it has opened a cell. Then the workbook has to be
/// taken back. `asked` knows what was closed at the edit.
pub(in crate::edits) fn make_undo(
    part: AllowedUndo,
    workbook: &mut impl UndoableWorkbook,
    given: &Permissions,
    asked: &Asked<'_>,
) -> Result<Option<Problem>, ChangeRefusal> {
    let kept = if let EditPart::Move(own) = part.part() {
        CellsToKeepClosed::before(&[&own.moved], workbook, asked)
    } else {
        None
    };
    workbook.make_undo(Compared(part))?;
    Ok(kept.and_then(|cells| cells.opened(workbook, &Asked::for_edit(given))))
}

struct CellsToKeepClosed {
    /// With a protected range, or protected as a whole.
    sheets: Vec<EditedSheet>,
    /// Those that a range closed before the moves, where they are after them.
    cells: Vec<SheetArea>,
}

impl CellsToKeepClosed {
    /// `None` when no lock can say something else afterwards, or no closed cell moves.
    /// Everything that the moves change is then open to whoever makes them, and that person may
    /// also open what a lock reads there.
    fn before(
        moves: &[&MoveChange],
        workbook: &dyn ProtectedWorkbook,
        asked: &Asked<'_>,
    ) -> Option<Self> {
        if moves.is_empty() {
            return None;
        }
        let sheets = workbook.sheets_with_locks();
        let ranges_on =
            |sheet: &EditedSheet| closed_ranges(workbook, asked, &sheet.sheet_id, &[sheet.whole]);
        // Asked once for all ranges: each of them can have a row of its own.
        let of_ranges = sheets.iter().flat_map(|sheet| {
            let ranges = ranges_on(sheet).into_iter();
            ranges.map(|range| read_along(&range, &sheet.sheet_id, moves, workbook))
        });
        let read: Option<Vec<_>> = of_ranges.collect();
        if read.is_some_and(|areas| !workbook.has_calculated_cells(&areas.concat())) {
            return None;
        }

        // Cells that a protected sheet locks stay locked wherever they go.
        let locked = sheets
            .iter()
            .filter(|sheet| workbook.sheet_protection(&sheet.sheet_id).is_some())
            .flat_map(|sheet| {
                let areas = workbook.locked_by_format(&on_sheet(&sheet.sheet_id, sheet.whole));
                areas
                    .into_iter()
                    .map(|area| on_sheet(&sheet.sheet_id, area))
            });
        let takes_locked = moves_any(moves, locked).1;
        let in_ranges = sheets.iter().flat_map(|sheet| {
            let ranges = ranges_on(sheet).into_iter();
            ranges.flat_map(|range| {
                let areas = range.areas.as_slice().iter();
                let own: Vec<_> = areas.map(|&area| on_sheet(&sheet.sheet_id, area)).collect();
                own
            })
        });
        if !takes_locked && !moves_any(moves, in_ranges).1 {
            return None;
        }

        let closed = sheets
            .iter()
            .flat_map(|sheet| closed_on(sheet, workbook, asked));
        let (cells, takes_closed) = moves_any(moves, closed);
        (takes_locked || takes_closed).then_some(Self { sheets, cells })
    }

    /// Asked after the moves. Everything is calculated again by then.
    fn opened(&self, workbook: &dyn ProtectedWorkbook, asked: &Asked<'_>) -> Option<Problem> {
        self.sheets.iter().find_map(|sheet| {
            let closed_now = closed_on(sheet, workbook, asked).into_iter();
            let closed: AreaIndex = closed_now.map(|cells| cells.area).collect();
            let kept = self.cells.iter();
            let own = kept.filter(|cells| cells.sheet_id == sheet.sheet_id);
            let opened = own.flat_map(|cells| {
                let still: Vec<_> = closed.meeting(cells.area).collect();
                cells.area.without_all(&still)
            });
            opened_cells_problem(sheet, &opened.collect::<Vec<_>>())
        })
    }
}

/// The cells where they are after the moves, and whether one has another place then.
fn moves_any(
    moves: &[&MoveChange],
    cells: impl IntoIterator<Item = SheetArea>,
) -> (Vec<SheetArea>, bool) {
    let before = cells.into_iter().collect::<OthersCells>().areas();
    let after = places_after(moves, before.clone());
    let is_moved = after != before;
    (after, is_moved)
}

/// The cells that have to hold plain values, so that the lock surely says the same for each cell
/// after these moves. `None` when nothing proves that, and then the locks are compared. It is
/// proven when the lock reads only the row of its cell, on its own sheet, and each move is one of
/// these:
///
/// - **Whole rows come, go or move.** All that the lock reads goes with its cell. Columns aren't
///   here: a reference over several of them grows or shrinks.
/// - **Rows are sorted** together with the range and all that it reads, or beside both.
/// - **Cells move on other sheets.**
fn read_along(
    range: &ProtectedRange,
    sheet_id: &SheetId,
    moves: &[&MoveChange],
    workbook: &dyn ProtectedWorkbook,
) -> Option<Vec<SheetArea>> {
    let Some(lock) = &range.locked_when else {
        return Some(Vec::new());
    };
    if !workbook.names_all_it_reads(lock) {
        return None;
    }

    let own = range.areas.as_slice();
    let mut read = Vec::new();
    for reference in lock_references(workbook, range, lock) {
        let is_elsewhere = reference.sheet_id.as_ref().is_some_and(|id| id != sheet_id);
        let is_beside = reference.rows.map(EndFromCell::distance) == [Some(0); 2];
        if is_elsewhere || !is_beside || reads_other_lines(&reference) {
            return None;
        }
        for area in own {
            // The last cell can read another column than the first one.
            let [first, last] =
                [area.first(), area.last()].map(|cell| reference.seen_from(cell).columns);
            let columns = Lines::between(Axis::Column, first.first.line, last.last.line)?;
            read.push(area.with_lines(columns));
        }
    }

    let areas = own.iter().chain(&read);
    let columns: Vec<Lines> = areas.map(|area| area.lines(Axis::Column)).collect();
    let is_proven = moves.iter().all(|moved| match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Lines(lines),
        } => sheet != sheet_id || lines.axis() == Axis::Row,
        MoveChange::Shift { sheet, .. } => sheet != sheet_id,
        MoveChange::CutToSheet { source, target, .. } => ![source, target].contains(&sheet_id),
        MoveChange::Permute(sort) => {
            sort.sheet_id() != sheet_id || goes_or_stays(&columns, sort.columns())
        }
    });
    let cells = read.into_iter().map(|area| on_sheet(sheet_id, area));
    is_proven.then(|| cells.collect())
}

/// Whether all of these columns are among the sorted ones, or none is.
fn goes_or_stays(columns: &[Lines], sorted: &[Lines]) -> bool {
    let meets = |own: &Lines| sorted.iter().any(|lines| lines.meets(*own));
    let covers = |own: &Lines| sorted.iter().any(|lines| lines.covers(*own));
    columns.iter().all(covers) || !columns.iter().any(meets)
}

fn closed_on(
    sheet: &EditedSheet,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<SheetArea> {
    let sheet_id = &sheet.sheet_id;
    let ranges = closed_ranges(workbook, asked, sheet_id, &[sheet.whole]);
    let closed = ranges
        .iter()
        .flat_map(|range| closed_cells(workbook, sheet_id, range, &[sheet.whole], asked));
    closed.map(|cells| on_sheet(sheet_id, cells.area)).collect()
}
