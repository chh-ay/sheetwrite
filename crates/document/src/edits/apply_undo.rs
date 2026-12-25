//! Takes back what a person did, or does it again, where the locks allow it.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::{Change, ChangeRefusal, NoRoom, WrittenCells};
use crate::edits::allowed_change::AllowedChange;
use crate::edits::apply::{EditOptions, OnRefusedCell, Permissions};
use crate::edits::closed_cells::{closed_ranges, refused_cells};
use crate::edits::open_cells::open_cells;
use crate::edits::plan::PlannedList;
use crate::edits::problems::{change_problem, changed_by_other, RefusedCells};
use crate::edits::result::EditResult;
use crate::edits::target::Target;
use crate::edits::workbook::{UndoList, UndoableWorkbook};
use crate::object_type::ObjectType;
use crate::problem::Problem;
use crate::undo_step::UndoStep;

/// What becomes of the step that was to be undone or done again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepAfter {
    /// It was made, at least in part. What takes that back is the new step.
    Made,
    /// It can still work, later or in part.
    Kept,
    /// It was judged, and nothing of it can be made.
    Dropped,
}

/// The cells of a change that are closed to the caller.
struct ClosedOfChange {
    closed: Vec<Area>,
    problems: Vec<Problem>,
}

/// Leaves out what somebody else wrote since, and cells that are locked before and after:
/// an undo that opens a row may write to it.
pub fn apply_undo(
    step: &UndoStep,
    mut workbook: impl UndoableWorkbook,
    options: &EditOptions,
) -> (EditResult, StepAfter) {
    let revision_before = workbook.local_revision();
    let mut list = PlannedList::default();

    let Ok(mine) = step.left() else {
        workbook.take_back();
        let refusal = ChangeRefusal::NoRoom(NoRoom::Memory);
        return refused(list, refusal, revision_before);
    };
    let left_out = mine.left_out.iter().filter_map(|left_out| {
        let sheet = workbook.sheet_with_id(&left_out.sheet_id)?;
        changed_by_other(&sheet, &left_out.areas)
    });
    list.problems.extend(left_out);

    let left = match judged(&mine.changes, &mut workbook, options, &mut list) {
        Ok(left) => left,
        Err(refusal) => {
            workbook.take_back();
            return refused(list, refusal, revision_before);
        }
    };
    if list.is_refused || left.is_empty() {
        workbook.take_back();
        let step = if left.is_empty() {
            StepAfter::Dropped
        } else {
            StepAfter::Kept
        };
        return (EditResult::new(list, revision_before), step);
    }

    list.written_cells = left
        .iter()
        .flat_map(|change| references(change, &workbook))
        .collect();
    let allowed = left.into_iter().map(AllowedChange::undone).collect();
    if let Err(refusal) = workbook.make(allowed) {
        workbook.take_back();
        return refused(list, refusal, revision_before);
    }

    match workbook.finish(UndoList::Added) {
        Ok(revision) => (EditResult::new(list, revision), StepAfter::Made),
        Err(refusal) => refused(list, refusal, revision_before),
    }
}

fn refused(
    mut list: PlannedList,
    refusal: ChangeRefusal,
    local_revision: u32,
) -> (EditResult, StepAfter) {
    let step = if can_work_later(&refusal) {
        StepAfter::Kept
    } else {
        StepAfter::Dropped
    };
    list.refuse(change_problem(refusal));

    (EditResult::new(list, local_revision), step)
}

/// Nobody has judged the step yet: its cells aren't loaded, or edits have to be saved
/// first. Making room for the others would only put a newer step in front of it.
const fn can_work_later(refusal: &ChangeRefusal) -> bool {
    match refusal {
        ChangeRefusal::NotLoaded(_) | ChangeRefusal::NoRoom(NoRoom::UnsavedCells { .. }) => true,
        ChangeRefusal::NoRoom(NoRoom::Formulas | NoRoom::Memory)
        | ChangeRefusal::NoSuchSheet(_)
        | ChangeRefusal::OutsideSheet(_)
        | ChangeRefusal::Document(_)
        | ChangeRefusal::NotMadeHere => false,
    }
}

/// The changes without the cells that stay closed. Reports those in the list.
fn judged(
    changes: &[Change],
    workbook: &mut impl UndoableWorkbook,
    options: &EditOptions,
    list: &mut PlannedList,
) -> Result<Vec<Change>, ChangeRefusal> {
    let given = &options.permissions;
    let before = closed_in(changes, workbook, given)?;
    if before.iter().all(|one| one.closed.is_empty()) {
        return Ok(changes.to_vec());
    }

    let after = after_making(changes, changes, workbook, given)?;
    let mut left_out = closed_both_times(changes, &before, &after);
    if left_out.iter().any(|areas| !areas.is_empty()) {
        // A lock can depend on a cell that is left out, so what the first trial opened can
        // stay closed.
        let left = without(changes, &left_out)?;
        let after_that = after_making(&left, changes, workbook, given)?;
        let still_closed = closed_both_times(changes, &before, &after_that);
        if still_closed != left_out {
            left_out = before.iter().map(|one| one.closed.clone()).collect();
        }
    }

    let is_whole = left_out.iter().all(Vec::is_empty);
    if !is_whole {
        let is_skipping = options.on_refused_cell == OnRefusedCell::Skip;
        list.is_refused |= !is_skipping;
        let problems = before
            .into_iter()
            .zip(&left_out)
            .filter(|(_, areas)| !areas.is_empty())
            .flat_map(|(one, _)| one.problems);
        list.problems.extend(problems.map(|problem| {
            if is_skipping {
                problem.as_warning()
            } else {
                problem
            }
        }));
    }

    without(changes, &left_out)
}

/// What is closed in the cells of `asked` once `made` are made. They are taken back.
fn after_making(
    made: &[Change],
    asked: &[Change],
    workbook: &mut impl UndoableWorkbook,
    given: &Permissions,
) -> Result<Vec<ClosedOfChange>, ChangeRefusal> {
    let on_trial = made.iter().cloned().map(AllowedChange::undone).collect();
    workbook.on_trial(on_trial, |tried| closed_in(asked, tried, given))?
}

/// One entry for each change.
fn closed_in(
    changes: &[Change],
    workbook: &impl UndoableWorkbook,
    given: &Permissions,
) -> Result<Vec<ClosedOfChange>, ChangeRefusal> {
    changes
        .iter()
        .map(|change| closed_of(change, workbook, given))
        .collect()
}

fn closed_of(
    change: &Change,
    workbook: &impl UndoableWorkbook,
    given: &Permissions,
) -> Result<ClosedOfChange, ChangeRefusal> {
    let mut found = ClosedOfChange {
        closed: Vec::new(),
        problems: Vec::new(),
    };
    let Some(WrittenCells { sheet_id, areas }) = judged_cells(change)? else {
        return Ok(found);
    };
    if closed_ranges(workbook, given, sheet_id, &areas).is_empty() {
        return Ok(found);
    }

    let sheet = workbook
        .sheet_with_id(sheet_id)
        .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;
    for area in areas {
        let target = Target {
            sheet: &sheet,
            area,
        };
        for RefusedCells { problem, areas } in refused_cells(&target, workbook, given) {
            found.closed.extend(areas);
            found.problems.push(problem);
        }
    }

    Ok(found)
}

/// `None` for a change that no lock stops: the marks of spills say what the sheet shows
/// already. The locks of moves and of other objects aren't asked here yet, so those are
/// refused.
fn judged_cells(change: &Change) -> Result<Option<WrittenCells<'_>>, ChangeRefusal> {
    if let Change::Document(changes) = change {
        let mut keys = changes.objects.iter().map(|(key, _)| key);
        if changes.tabs.is_empty()
            && changes.settings.is_empty()
            && keys.all(|key| key.object_type == ObjectType::SpillHolder)
        {
            return Ok(None);
        }
    }

    change
        .written_cells()
        .map(Some)
        .ok_or(ChangeRefusal::NotMadeHere)
}

/// For each change, the cells that both lists close.
fn closed_both_times(
    changes: &[Change],
    before: &[ClosedOfChange],
    after: &[ClosedOfChange],
) -> Vec<Vec<Area>> {
    let areas = changes.iter().map(Change::written_cells);

    areas
        .zip(before.iter().zip(after))
        .map(|(written, (one, other))| {
            let areas = written
                .map_or_else(Vec::new, |cells| cells.areas)
                .into_iter();
            areas
                .flat_map(|area| {
                    let mut open = open_cells(area, &one.closed);
                    open.extend(open_cells(area, &other.closed));
                    open_cells(area, &open)
                })
                .collect()
        })
        .collect()
}

/// `left_out` has one entry for each change.
fn without(changes: &[Change], left_out: &[Vec<Area>]) -> Result<Vec<Change>, ChangeRefusal> {
    let mut left = Vec::with_capacity(changes.len());
    for (change, areas) in changes.iter().zip(left_out) {
        if areas.is_empty() {
            left.push(change.clone());
            continue;
        }

        match change.without(areas) {
            Ok(AfterEarlier::Left { changes, .. }) => left.extend(changes),
            Ok(AfterEarlier::NoLongerFits) => {}
            Err(_) => return Err(ChangeRefusal::NoRoom(NoRoom::Memory)),
        }
    }

    Ok(left)
}

fn references(change: &Change, workbook: &impl UndoableWorkbook) -> Vec<A1Reference> {
    let Some(WrittenCells { sheet_id, areas }) = change.written_cells() else {
        return Vec::new();
    };
    let sheet = workbook.sheet_with_id(sheet_id);
    let name = sheet.as_ref().map(|found| found.name.as_str());

    areas
        .into_iter()
        .map(|area| A1Reference::new(name, area))
        .collect()
}
