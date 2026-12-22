//! The cells that protected ranges close to the caller.

use std::iter::repeat;

use sheetwrite_base::{Area, Axis, CellPos};

use crate::edits::apply::EditOptions;
use crate::edits::target::cells_of;
use crate::edits::workbook::{EditedWorkbook, LockState};
use crate::formula::{EndFromCell, Formula, ReferenceFromCell};
use crate::ids::SheetId;
use crate::protected_range::ProtectedRange;

/// Cells that lie together and are closed for the same reason.
pub(super) struct ClosedCells {
    pub(super) area: Area,
    pub(super) reason: ClosedBy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClosedBy {
    /// The range has no lock, so it closes all its cells.
    Range,
    Lock(LockState),
    /// Nobody can tell which cells the lock reads, so an edit could part a cell
    /// from what locks it.
    LockOfUnknownCells,
    /// The lock reads other rows or columns than those of the cell. What it says
    /// for one row could then be about another.
    LockOfOtherLines,
}

/// The ranges of the sheet that the caller has no permission for.
pub(super) fn closed_ranges<'w>(
    workbook: &'w dyn EditedWorkbook,
    options: &EditOptions,
    sheet_id: &SheetId,
) -> Vec<&'w ProtectedRange> {
    let mut ranges = workbook.protected_ranges(sheet_id);
    ranges.retain(|range| {
        // A range without a permission is closed to everyone.
        range.permission.as_ref().is_none_or(|needed| {
            !workbook.permissions().contains(needed) && !options.permissions.contains(needed)
        })
    });

    ranges
}

/// The cells of the area that the range closes, as they are before any edit.
pub(super) fn closed_cells(
    workbook: &dyn EditedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
    area: Area,
) -> Vec<ClosedCells> {
    let own = range.areas.as_slice().iter();
    let places = own.filter_map(|cells| cells.intersection(area));
    let all_closed_by = |reason| {
        move |place| ClosedCells {
            area: place,
            reason,
        }
    };

    let Some(lock) = &range.locked_when else {
        return places.map(all_closed_by(ClosedBy::Range)).collect();
    };
    if !workbook.names_all_it_reads(lock) {
        let reason = ClosedBy::LockOfUnknownCells;
        return places.map(all_closed_by(reason)).collect();
    }
    if lock_references(workbook, range, lock)
        .iter()
        .any(reads_other_lines)
    {
        let reason = ClosedBy::LockOfOtherLines;
        return places.map(all_closed_by(reason)).collect();
    }

    let first_cell = range.areas.first_cell();
    let is_same_across_row = workbook.is_same_across_row(lock);
    places
        .flat_map(|place| {
            // One cell of a row can speak for all of them.
            let asked = if is_same_across_row {
                let first = place.first();
                Area::new(
                    first,
                    CellPos {
                        row: place.last().row,
                        col: first.col,
                    },
                )
            } else {
                place
            };

            let states = workbook.lock_states(sheet_id, lock, first_cell, asked);
            let mut closed = locked_runs(asked, &states);
            for run in closed.iter_mut().filter(|_| is_same_across_row) {
                run.area = place.with_lines(run.area.lines(Axis::Row));
            }
            closed
        })
        .collect()
}

/// What the lock reads, as seen from each cell. Not all of it when the workbook
/// says that the lock doesn't name all.
pub(super) fn lock_references(
    workbook: &dyn EditedWorkbook,
    range: &ProtectedRange,
    lock: &Formula,
) -> Vec<ReferenceFromCell> {
    workbook
        .formula_references()
        .references_from(lock, range.areas.first_cell())
}

fn reads_other_lines(reference: &ReferenceFromCell) -> bool {
    let ends = [reference.rows, reference.columns].into_iter().flatten();
    ends.filter_map(EndFromCell::distance)
        .any(|distance| distance != 0)
}

/// `states` go down each column of `asked`. A cell without one is locked: what
/// nobody answered must not open a cell.
fn locked_runs(asked: Area, states: &[LockState]) -> Vec<ClosedCells> {
    let answers = states.iter().copied().chain(repeat(LockState::Locked));
    let mut runs: Vec<ClosedCells> = Vec::new();

    for (at, state) in cells_of(asked).zip(answers) {
        if state == LockState::Open {
            continue;
        }

        let reason = ClosedBy::Lock(state);
        let above = runs.last_mut().filter(|run| {
            let last = run.area.last();
            run.reason == reason && last.col == at.col && last.row.index() + 1 == at.row.index()
        });
        match above {
            Some(run) => run.area = Area::new(run.area.first(), at),
            None => runs.push(ClosedCells {
                area: Area::new(at, at),
                reason,
            }),
        }
    }

    runs
}
