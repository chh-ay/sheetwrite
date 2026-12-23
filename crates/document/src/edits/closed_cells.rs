//! The cells that protected ranges close to the caller.

use std::iter::repeat;

use sheetwrite_base::{Area, Axis, CellPos};

use crate::edits::apply::Permissions;
use crate::edits::target::cells_of;
use crate::edits::workbook::{LockState, ProtectedWorkbook};
use crate::formula::{EndFromCell, Formula, ReferenceFromCell};
use crate::ids::SheetId;
use crate::problem::ProblemCode;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;

/// Cells that lie together and are closed for the same reason.
pub(super) struct ClosedCells {
    /// The number that came with their area.
    pub(super) operation: u32,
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
    /// An earlier edit of the same list can change what the lock says, and the list
    /// is planned before any of it is made.
    LockChangedBefore,
}

impl ClosedBy {
    pub(super) const fn code(self) -> ProblemCode {
        match self {
            Self::Range => ProblemCode::Protected,
            Self::Lock(LockState::NotLoaded) => ProblemCode::NotLoaded,
            Self::Lock(
                LockState::Open | LockState::Locked | LockState::Text | LockState::Error(_),
            )
            | Self::LockOfUnknownCells
            | Self::LockOfOtherLines => ProblemCode::Locked,
            Self::LockChangedBefore => ProblemCode::LockChanged,
        }
    }
}

/// The ranges of the sheet that the caller has no permission for, neither from the
/// workbook nor `given` for this call.
pub(super) fn closed_ranges<'w>(
    workbook: &'w dyn ProtectedWorkbook,
    given: &Permissions,
    sheet_id: &SheetId,
) -> Vec<&'w ProtectedRange> {
    let mut ranges = workbook.protected_ranges(sheet_id);
    ranges.retain(|range| {
        // A range without a permission is closed to everyone.
        range.permission.as_ref().is_none_or(|needed| {
            !workbook.permissions().contains(needed) && !given.contains(needed)
        })
    });

    ranges
}

/// The cells of the areas that the range closes, as they are now, in the order of
/// the areas. Each area has the number of its operation.
pub(super) fn closed_cells(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
    areas: &[(u32, Area)],
) -> Vec<ClosedCells> {
    let places: Vec<(u32, Area)> = places_in(range, areas).collect();
    if places.is_empty() {
        return Vec::new();
    }

    let lock = match reason_for_all(workbook, range) {
        Err(reason) => return all_cells(range, areas, reason),
        Ok(lock) => lock,
    };

    // One cell of a row can speak for all of them.
    let is_same_across_row = workbook.is_same_across_row(lock);
    let asked: Vec<Area> = places
        .iter()
        .map(|&(_, place)| {
            if is_same_across_row {
                first_column_of(place)
            } else {
                place
            }
        })
        .collect();
    let states = workbook.lock_states(sheet_id, lock, range.areas.first_cell(), &asked);
    // What nobody answered must not open a cell.
    let mut answers = states.into_iter().chain(repeat(LockState::Locked));

    let mut closed = Vec::new();
    for ((operation, place), asked_area) in places.into_iter().zip(asked) {
        for (run, state) in locked_runs(asked_area, &mut answers) {
            closed.push(ClosedCells {
                operation,
                area: if is_same_across_row {
                    place.with_lines(run.lines(Axis::Row))
                } else {
                    run
                },
                reason: ClosedBy::Lock(state),
            });
        }
    }

    closed
}

/// All cells that the areas share with the range.
pub(super) fn all_cells(
    range: &ProtectedRange,
    areas: &[(u32, Area)],
    reason: ClosedBy,
) -> Vec<ClosedCells> {
    let closed = places_in(range, areas).map(|(operation, area)| ClosedCells {
        operation,
        area,
        reason,
    });
    closed.collect()
}

fn places_in<'r>(
    range: &'r ProtectedRange,
    areas: &'r [(u32, Area)],
) -> impl Iterator<Item = (u32, Area)> + 'r {
    let own = range.areas.as_slice();
    areas.iter().flat_map(move |&(operation, area)| {
        let shared = own.iter().filter_map(move |cells| cells.intersection(area));
        shared.map(move |place| (operation, place))
    })
}

/// The lock that says for each cell whether it is closed, or why all of them are.
fn reason_for_all<'r>(
    workbook: &dyn ProtectedWorkbook,
    range: &'r ProtectedRange,
) -> Result<&'r Formula, ClosedBy> {
    let lock = range.locked_when.as_ref().ok_or(ClosedBy::Range)?;
    if !workbook.names_all_it_reads(lock) {
        return Err(ClosedBy::LockOfUnknownCells);
    }

    let references = lock_references(workbook, range, lock);
    if references.iter().any(reads_other_lines) {
        return Err(ClosedBy::LockOfOtherLines);
    }

    Ok(lock)
}

/// The cells whose contents decide which cells of a range are locked.
pub(super) struct LockInputs {
    areas: Vec<SheetArea>,
    /// Whatever is written can change them.
    are_calculated: bool,
}

impl LockInputs {
    /// `None` for a range that no other cell opens or closes.
    pub(super) fn new(
        workbook: &dyn ProtectedWorkbook,
        sheet_id: &SheetId,
        range: &ProtectedRange,
    ) -> Option<Self> {
        let lock = reason_for_all(workbook, range).ok()?;
        let references = lock_references(workbook, range, lock);
        let own = range.areas.as_slice();
        let areas: Vec<SheetArea> = own
            .iter()
            .flat_map(|cells| {
                references.iter().filter_map(|reference| {
                    let first = reference.seen_from(cells.first()).area()?;
                    let last = reference.seen_from(cells.last()).area()?;
                    Some(SheetArea {
                        sheet_id: reference
                            .sheet_id
                            .clone()
                            .unwrap_or_else(|| sheet_id.clone()),
                        area: Area::new(first.first(), last.last()),
                    })
                })
            })
            .collect();
        let mut read = areas.iter();
        let are_calculated = read.any(|cells| workbook.has_calculated_cells(cells));

        Some(Self {
            areas,
            are_calculated,
        })
    }

    pub(super) fn can_change_with(&self, sheet_id: &SheetId, written: Area) -> bool {
        let mut areas = self.areas.iter();
        self.are_calculated
            || areas.any(|read| read.sheet_id == *sheet_id && read.area.intersects(written))
    }
}

const fn first_column_of(area: Area) -> Area {
    let first = area.first();
    let last = CellPos {
        row: area.last().row,
        col: first.col,
    };

    Area::new(first, last)
}

/// What the lock reads, as seen from each cell. Not all of it when the workbook
/// says that the lock doesn't name all.
pub(super) fn lock_references(
    workbook: &dyn ProtectedWorkbook,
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

/// Takes an answer for each cell, down each column of `asked`.
fn locked_runs(
    asked: Area,
    answers: &mut impl Iterator<Item = LockState>,
) -> Vec<(Area, LockState)> {
    let mut runs: Vec<(Area, LockState)> = Vec::new();

    // The cells come first: a zip takes an answer only for a cell that is there.
    for (at, state) in cells_of(asked).zip(answers) {
        if state == LockState::Open {
            continue;
        }

        let above = runs.last_mut().filter(|(run, same)| {
            let last = run.last();
            *same == state && last.col == at.col && last.row.index() + 1 == at.row.index()
        });
        match above {
            Some((run, _)) => *run = Area::new(run.first(), at),
            None => runs.push((Area::new(at, at), state)),
        }
    }

    runs
}
