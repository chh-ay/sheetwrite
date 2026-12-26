//! What protected ranges and protected sheets close to the caller.

use std::iter::repeat;

use sheetwrite_base::{Area, Axis, Lines};

use crate::edits::apply::Permissions;
use crate::edits::problems::{
    locked_by_format_problem, refused_by_reason, sheet_problem, RefusedCells,
};
use crate::edits::target::{cells_of, Target};
use crate::edits::workbook::{EditedSheet, LockState, ProtectedWorkbook};
use crate::formula::{EndFromCell, Formula, ReferenceFromCell};
use crate::ids::SheetId;
use crate::problem::{Problem, ProblemCode};
use crate::protected_range::ProtectedRange;
use crate::sheet_protection::SheetAction;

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
) -> Option<Problem> {
    let protection = workbook.sheet_protection(&sheet.sheet_id)?;
    (!protection.allows(action)).then(|| sheet_problem(sheet, action))
}

/// The cells of the target whose content the caller may not change, by range and reason.
pub(super) fn refused_content(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    let mut refused = refused_by_ranges(target, workbook, given);
    refused.extend(locked_on_sheet(target, workbook));
    refused
}

/// The cells of the target that a protected sheet locks.
pub(super) fn locked_on_sheet(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
) -> Option<RefusedCells> {
    workbook.sheet_protection(&target.sheet.sheet_id)?;
    let areas = workbook.locked_by_format(&target.sheet_area(target.area));
    locked_by_format_problem(target.sheet, areas)
}

/// The cells of the target whose format the caller may not change. As in Excel, anybody
/// may clear the format of cells that aren't locked. They are locked then.
pub(super) fn refused_formats(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
    is_clear: bool,
) -> Vec<RefusedCells> {
    let mut refused = refused_by_ranges(target, workbook, given);
    let on_sheet = refused_on_sheet(target.sheet, SheetAction::FormatCells, workbook);
    let Some(problem) = on_sheet else {
        return refused;
    };
    if is_clear {
        refused.extend(locked_on_sheet(target, workbook));
    } else {
        refused.push(RefusedCells {
            problem: problem.at(target.reference(target.area)),
            areas: vec![target.area],
        });
    }

    refused
}

fn refused_by_ranges(
    target: &Target<'_>,
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
) -> Vec<RefusedCells> {
    let formulas = workbook.formula_references();
    let sheet_id = &target.sheet.sheet_id;

    closed_ranges(workbook, given, sheet_id, &[target.area])
        .iter()
        .flat_map(|range| {
            let closed = closed_cells(workbook, sheet_id, range, target.area);
            refused_by_reason(range, target.sheet, &closed, formulas)
        })
        .collect()
}

/// The ranges on the areas that the caller has no permission for, neither from the
/// workbook nor `given` for this call.
pub(super) fn closed_ranges(
    workbook: &dyn ProtectedWorkbook,
    given: &Permissions,
    sheet_id: &SheetId,
    areas: &[Area],
) -> Vec<ProtectedRange> {
    let mut ranges = workbook.protected_ranges(sheet_id, areas);
    ranges.retain(|range| {
        // A range without a permission is closed to everyone.
        range.permission.as_ref().is_none_or(|needed| {
            !workbook.permissions().contains(needed) && !given.contains(needed)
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
) -> Vec<ClosedCells> {
    let own = range.areas.as_slice().iter();
    let places = own.filter_map(|cells| cells.intersection(area));
    let LockOfEachCell { lock, references } = match lock_of_each_cell(workbook, range) {
        Err(reason) => {
            let closed = places.map(|place| ClosedCells {
                area: place,
                reason,
            });
            return closed.collect();
        }
        Ok(found) => found,
    };

    let first_cell = range.areas.first_cell();
    // Every cell of a row that says the same for all, and behind the stored cells of all
    // sheets every line: the lock reads the same there.
    let speaks_from = [
        reads_one_row(&references).then(|| workbook.first_blank_line(Axis::Row)),
        if workbook.is_same_across_row(lock) {
            Some(0)
        } else {
            reads_one_column(&references).then(|| workbook.first_blank_line(Axis::Column))
        },
    ];
    places
        .flat_map(|place| {
            let asked = [Axis::Row, Axis::Column].into_iter().zip(speaks_from).fold(
                place,
                |area, (axis, from)| {
                    let lines = place.lines(axis);
                    let place_end = lines.last();
                    let last = from.map_or(place_end, |line| line.clamp(lines.first(), place_end));
                    Lines::between(axis, lines.first(), last)
                        .map_or(area, |some| area.with_lines(some))
                },
            );

            let states = workbook.lock_states(sheet_id, lock, first_cell, asked);
            let mut closed = locked_runs(asked, &states);
            for run in &mut closed {
                run.area = said_for_all(run.area, asked, place);
            }
            closed
        })
        .collect()
}

/// `run` with the lines of `place` for which the last ones of `asked` speak.
fn said_for_all(run: Area, asked: Area, place: Area) -> Area {
    [Axis::Row, Axis::Column]
        .into_iter()
        .fold(run, |area, axis| {
            let lines = run.lines(axis);
            if lines.last() != asked.lines(axis).last() {
                return area;
            }
            Lines::between(axis, lines.first(), place.lines(axis).last())
                .map_or(area, |all| area.with_lines(all))
        })
}

struct LockOfEachCell<'r> {
    lock: &'r Formula,
    /// What it reads, as seen from the cell.
    references: Vec<ReferenceFromCell>,
}

/// The lock that says for each cell whether it is closed, or why all of them are.
fn lock_of_each_cell<'r>(
    workbook: &dyn ProtectedWorkbook,
    range: &'r ProtectedRange,
) -> Result<LockOfEachCell<'r>, ClosedBy> {
    let lock = range.locked_when.as_ref().ok_or(ClosedBy::Range)?;
    if !workbook.names_all_it_reads(lock) {
        return Err(ClosedBy::LockOfUnknownCells);
    }

    let references = lock_references(workbook, range, lock);
    if references.iter().any(reads_other_lines) {
        return Err(ClosedBy::LockOfOtherLines);
    }

    Ok(LockOfEachCell { lock, references })
}

/// Whether each reference stays in the cell's own row or in rows that are the same for all
/// cells. `$A$1:$A5` in row 5 doesn't: it grows with the row, and so does the count of its
/// blank cells.
fn reads_one_row(references: &[ReferenceFromCell]) -> bool {
    references
        .iter()
        .all(|reference| goes_along(&reference.rows))
}

fn reads_one_column(references: &[ReferenceFromCell]) -> bool {
    references
        .iter()
        .all(|reference| goes_along(&reference.columns))
}

fn goes_along(ends: &[EndFromCell]) -> bool {
    let mut own = ends.iter().map(|end| end.distance().is_some());
    let first = own.next();
    own.all(|one| Some(one) == first)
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
