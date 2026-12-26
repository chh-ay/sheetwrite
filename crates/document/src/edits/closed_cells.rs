//! What protected ranges and protected sheets close to the caller.

use std::iter::repeat;

use sheetwrite_base::{Area, Axis, CellPos};

use crate::block_area::cells_of;
use crate::edits::apply::Permissions;
use crate::edits::problems::{
    locked_by_format_problem, refused_by_reason, sheet_problem, RefusedCells,
};
use crate::edits::target::Target;
use crate::edits::workbook::{EditedSheet, LockState, ProtectedWorkbook};
use crate::formula::{EndFromCell, Formula, ReferenceFromCell};
use crate::ids::SheetId;
use crate::problem::ProblemCode;
use crate::protected_range::ProtectedRange;
use crate::sheet_protection::SheetAction;
use crate::undo_step::already_closed::{AlreadyClosed, Closer};

/// For whom the locks are asked, and what they said before.
#[derive(Clone, Copy)]
pub(super) struct Asked<'a> {
    /// For this call, besides the permissions of the workbook.
    given: &'a Permissions,
    already: Option<&'a AlreadyClosed>,
}

impl<'a> Asked<'a> {
    pub(super) const fn for_edit(given: &'a Permissions) -> Self {
        Self {
            given,
            already: None,
        }
    }

    pub(super) const fn for_undo(given: &'a Permissions, already: &'a AlreadyClosed) -> Self {
        Self {
            given,
            already: Some(already),
        }
    }

    /// The parts of the areas that count. For an undo, those that were closed right after
    /// its edit don't.
    pub(super) fn closed_since(
        &self,
        closer: &Closer,
        sheet_id: &SheetId,
        areas: Vec<Area>,
    ) -> Vec<Area> {
        match self.already {
            Some(already) => already.others_of(closer, sheet_id, &areas),
            None => areas,
        }
    }
}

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
        }
    }
}

/// Why a sheet that is protected as a whole doesn't allow this.
pub(super) fn refused_on_sheet(
    sheet: &EditedSheet,
    action: SheetAction,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let protection = workbook.sheet_protection(&sheet.sheet_id)?;
    if protection.allows(action) {
        return None;
    }

    let closer = Closer::ForbiddenAction(action);
    let areas = asked.closed_since(&closer, &sheet.sheet_id, vec![sheet.cells]);
    (!areas.is_empty()).then(|| RefusedCells {
        problem: sheet_problem(sheet, action),
        areas,
        closer,
    })
}

/// The cells of the target whose content the caller may not change, by range and reason.
pub(super) fn refused_content(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let mut refused = refused_by_ranges(target, workbook, asked);
    refused.extend(locked_on_sheet(target, workbook, asked));
    refused
}

/// The cells of the target that a protected sheet locks.
pub(super) fn locked_on_sheet(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Option<RefusedCells> {
    let sheet_id = &target.sheet.sheet_id;
    workbook.sheet_protection(sheet_id)?;
    let locked = workbook.locked_by_format(&target.sheet_area(target.area));
    let areas = asked.closed_since(&Closer::ProtectedSheet, sheet_id, locked);
    locked_by_format_problem(target.sheet, areas)
}

/// The cells of the target whose format the caller may not change. As in Excel, anybody
/// may clear the format of cells that aren't locked. They are locked then.
pub(super) fn refused_formats(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
    is_clear: bool,
) -> Vec<RefusedCells> {
    let mut refused = refused_by_ranges(target, workbook, asked);
    let forbidden = refused_on_sheet(target.sheet, SheetAction::FormatCells, workbook, asked);
    let Some(on_sheet) = forbidden else {
        return refused;
    };
    if is_clear {
        refused.extend(locked_on_sheet(target, workbook, asked));
    } else {
        refused.push(RefusedCells {
            problem: on_sheet.problem.at(target.reference(target.area)),
            areas: vec![target.area],
            ..on_sheet
        });
    }

    refused
}

fn refused_by_ranges(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
) -> Vec<RefusedCells> {
    let formulas = workbook.formula_references();
    let sheet_id = &target.sheet.sheet_id;

    closed_ranges(workbook, asked, sheet_id, &[target.area])
        .iter()
        .flat_map(|range| {
            let closed = closed_cells(workbook, sheet_id, range, target.area, asked);
            refused_by_reason(range, target.sheet, &closed, formulas)
        })
        .collect()
}

/// The ranges on the areas that the caller has no permission for, neither from the
/// workbook nor `given` for this call.
pub(super) fn closed_ranges(
    workbook: &dyn ProtectedWorkbook,
    asked: &Asked<'_>,
    sheet_id: &SheetId,
    areas: &[Area],
) -> Vec<ProtectedRange> {
    let mut ranges = workbook.protected_ranges(sheet_id, areas);
    ranges.retain(|range| {
        // A range without a permission is closed to everyone.
        range.permission.as_ref().is_none_or(|needed| {
            !workbook.permissions().contains(needed) && !asked.given.contains(needed)
        })
    });

    ranges
}

/// The cells of the area that the range closes, as they are now.
pub(super) fn closed_cells(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
    area: Area,
    asked: &Asked<'_>,
) -> Vec<ClosedCells> {
    let closer = Closer::Range(range.id.clone());
    let closed = closed_cells_now(workbook, sheet_id, range, area).into_iter();
    let since = closed.flat_map(|ClosedCells { area, reason }| {
        let areas = asked
            .closed_since(&closer, sheet_id, vec![area])
            .into_iter();
        areas.map(move |area| ClosedCells { area, reason })
    });
    since.collect()
}

fn closed_cells_now(
    workbook: &dyn ProtectedWorkbook,
    sheet_id: &SheetId,
    range: &ProtectedRange,
    area: Area,
) -> Vec<ClosedCells> {
    let own = range.areas.as_slice().iter();
    let places = own.filter_map(|cells| cells.intersection(area));
    let lock = match lock_of_each_cell(workbook, range) {
        Err(reason) => {
            let closed = places.map(|place| ClosedCells {
                area: place,
                reason,
            });
            return closed.collect();
        }
        Ok(lock) => lock,
    };

    let first_cell = range.areas.first_cell();
    let is_same_across_row = workbook.is_same_across_row(lock);
    places
        .flat_map(|place| {
            // One cell of a row can speak for all of them.
            let read = if is_same_across_row {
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

            let states = workbook.lock_states(sheet_id, lock, first_cell, read);
            let mut closed = locked_runs(read, &states);
            for run in closed.iter_mut().filter(|_| is_same_across_row) {
                run.area = place.with_lines(run.area.lines(Axis::Row));
            }
            closed
        })
        .collect()
}

/// The lock that says for each cell whether it is closed, or why all of them are.
fn lock_of_each_cell<'r>(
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
