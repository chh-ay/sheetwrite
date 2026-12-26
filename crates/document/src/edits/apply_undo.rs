//! Takes back what a person did, or does it again, where the locks allow it.

use sheetwrite_base::{Area, Cut, LineShift, Shift};

use crate::address::A1Reference;
use crate::block_area::cells_not_left_alone;
use crate::change::{on_sheet, Change, ChangeRefusal, NoRoom};
use crate::edits::allowed_change::{
    count_of_first_part, has_only_marks, AllowedChange, NotUndone, UndoneCells,
};
use crate::edits::apply::{changed_since, OnRefusedCell, Permissions};
use crate::edits::plan::PlannedList;
use crate::edits::problems::{beside_others, change_problem, changed_by_other, torn_by_other};
use crate::edits::result::{EditResult, NewPlace};
use crate::edits::workbook::{EditedSheet, UndoList, UndoableWorkbook};
use crate::ids::SheetId;
use crate::problem::Problem;
use crate::record::record;
use crate::sheet_area::SheetArea;
use crate::undo_step::{LeftOfStep, UndoStep};

/// What becomes of the step that was to be undone or done again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepAfter {
    /// It was made without these cells. What takes that back is the new step.
    Made { left_out: Vec<SheetArea> },
    /// It can still work, later or in part.
    Kept,
    /// It was judged, and nothing of it can be made.
    Dropped,
}

/// Why nothing of a step is made.
enum NotMade {
    Refused(ChangeRefusal),
    Closed(StepAfter),
}

impl From<ChangeRefusal> for NotMade {
    fn from(refusal: ChangeRefusal) -> Self {
        Self::Refused(refusal)
    }
}

record! {
    UndoOptions {
        on_refused_cell: OnRefusedCell = "onRefusedCell",
        /// For this call, besides those of the workbook.
        permissions: Permissions = "permissions",
        /// Refuses to undo when the workbook has changed since this revision.
        expected_local_revision: Option<u32> = "expectedLocalRevision",
    }
}

impl Default for UndoOptions {
    fn default() -> Self {
        Self {
            on_refused_cell: OnRefusedCell::RejectBatch,
            permissions: Permissions::default(),
            expected_local_revision: None,
        }
    }
}

/// Leaves out what somebody else wrote since, and what is closed to the person. A step that
/// moves cells is made whole or not at all.
pub fn apply_undo(
    step: &UndoStep,
    mut workbook: impl UndoableWorkbook,
    options: &UndoOptions,
) -> (EditResult, StepAfter) {
    let revision_before = workbook.local_revision();
    let mut list = PlannedList::default();
    if let Some(problem) = changed_since(options.expected_local_revision, &workbook) {
        list.refuse(problem);
        workbook.take_back();
        return (EditResult::new(list, revision_before), StepAfter::Kept);
    }

    let made = make_left_of(step, &mut workbook, options, &mut list);
    let finished = match made {
        Ok(_) if !list.has_changes() => {
            workbook.take_back();
            return (EditResult::new(list, revision_before), StepAfter::Dropped);
        }
        Ok(left_out) => workbook
            .finish(UndoList::Added)
            .map(|edit| (edit, StepAfter::Made { left_out })),
        Err(NotMade::Closed(after)) => {
            workbook.take_back();
            return (EditResult::new(list, revision_before), after);
        }
        Err(NotMade::Refused(refusal)) => {
            workbook.take_back();
            Err(refusal)
        }
    };

    match finished {
        Ok((edit, after)) => (EditResult::finished(list, edit), after),
        Err(refusal) => {
            let after = if can_work_later(&refusal) {
                StepAfter::Kept
            } else {
                StepAfter::Dropped
            };
            list.refuse(change_problem(refusal));
            (EditResult::new(list, revision_before), after)
        }
    }
}

/// What others have left of the step, and the cells that they wrote since.
#[expect(
    clippy::type_complexity,
    reason = "two plain lists; the limit for this lint goes up"
)]
fn changes_left(
    step: &UndoStep,
    workbook: &impl UndoableWorkbook,
    list: &mut PlannedList,
) -> Result<(Vec<Change>, Vec<SheetArea>), NotMade> {
    let Ok(left) = step.left() else {
        return Err(ChangeRefusal::NoRoom(NoRoom::Memory).into());
    };
    let problems = match left {
        LeftOfStep::Changes { changes, others } => return Ok((changes, others)),
        LeftOfStep::HeldBy(cells) => problems_of(&[cells], workbook, changed_by_other),
        LeftOfStep::HeldSheet(sheet_id) => {
            let sheet = workbook.sheet_with_id(&sheet_id);
            let held = sheet.and_then(|own| changed_by_other(&own, &[own.cells]));
            held.into_iter().collect()
        }
        LeftOfStep::Torn(cells) => problems_of(&cells, workbook, torn_by_other),
    };
    list.refuse_all(problems);
    Err(NotMade::Closed(StepAfter::Dropped))
}

/// Returns the closed cells that it left out.
fn make_left_of(
    step: &UndoStep,
    workbook: &mut impl UndoableWorkbook,
    options: &UndoOptions,
    list: &mut PlannedList,
) -> Result<Vec<SheetArea>, NotMade> {
    let (changes, others) = changes_left(step, workbook, list)?;
    let warnings = problems_of(&others, workbook, changed_by_other).into_iter();
    list.problems.extend(warnings.map(Problem::as_warning));

    for what in step.beside_others() {
        let warning = beside_others(what, &changes, workbook);
        list.problems.extend(warning.map(Problem::as_warning));
    }

    let is_whole = changes.iter().any(Change::moves_cells);
    let is_skipping = !is_whole && options.on_refused_cell == OnRefusedCell::Skip;
    let mut all_left_out = Vec::new();
    let mut rest = changes.as_slice();
    while !rest.is_empty() {
        let (part, behind) = rest.split_at(count_of_first_part(rest));
        rest = behind;

        if let Some(moved) = part.first().filter(|change| change.moves_cells()) {
            let allowed = match AllowedChange::undo_move(part, workbook, &options.permissions) {
                Ok(allowed) => allowed,
                Err(NotUndone::Refused(refusal)) => return Err(refusal.into()),
                Err(NotUndone::Closed(problems)) => {
                    list.refuse_all(problems);
                    return Err(NotMade::Closed(StepAfter::Dropped));
                }
            };
            list_moves(moved, workbook, list);
            list.note_change();
            workbook.make(allowed)?;
            continue;
        }

        let judged = AllowedChange::judge_undone_objects(part, workbook, &options.permissions);
        match judged {
            Ok(()) => {}
            Err(NotUndone::Refused(refusal)) => return Err(refusal.into()),
            Err(NotUndone::Closed(problems)) => {
                list.refuse_all(problems);
                return Err(NotMade::Closed(StepAfter::Dropped));
            }
        }

        let UndoneCells {
            allowed,
            left_out,
            problems,
        } = AllowedChange::undo_cells(part, workbook, &options.permissions)?;
        if is_skipping || left_out.is_empty() {
            list.problems
                .extend(problems.into_iter().map(Problem::as_warning));
        } else {
            list.refuse_all(problems);
            let has_open_cells = !is_whole && !allowed.is_empty();
            return Err(NotMade::Closed(if has_open_cells {
                StepAfter::Kept
            } else {
                StepAfter::Dropped
            }));
        }

        if !allowed.iter().all(|one| has_only_marks(one.change())) {
            list.note_change();
        }
        let changed = allowed.iter().map(AllowedChange::change);
        let written: Vec<_> = changed.flat_map(Change::touched_areas).collect();
        workbook.make(allowed)?;
        // Now a sheet that comes back has its name.
        let references = written.iter().map(|cells| reference(cells, workbook));
        list.written_cells.extend(references);
        all_left_out.extend(left_out);
    }

    Ok(all_left_out)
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

/// One problem for each sheet, so that a table that somebody filled is one of them.
fn problems_of(
    cells: &[SheetArea],
    workbook: &impl UndoableWorkbook,
    problem: impl Fn(&EditedSheet, &[Area]) -> Option<Problem>,
) -> Vec<Problem> {
    let by_sheet = cells.chunk_by(|one, next| one.sheet_id == next.sheet_id);
    let problems = by_sheet.filter_map(|on_sheet| {
        let sheet = workbook.sheet_with_id(&on_sheet.first()?.sheet_id)?;
        let areas: Vec<_> = on_sheet.iter().map(|cells| cells.area).collect();
        problem(&sheet, &areas)
    });
    problems.collect()
}

/// As an edit names what it moves and sorts.
fn list_moves(moved: &Change, workbook: &impl UndoableWorkbook, list: &mut PlannedList) {
    let named = |sheet_id: &SheetId, area| reference(&on_sheet(sheet_id, area), workbook);
    let shifted = |sheet_id: &SheetId, edit: LineShift, cells: Option<Area>| {
        let parts = cells.into_iter().flat_map(|area| edit.split(area));
        let moves = parts.filter(|(before, after)| before != after);
        let places = moves.map(|(before, after)| NewPlace {
            source: named(sheet_id, before),
            target: named(sheet_id, after),
        });
        places.collect()
    };
    let cut_from_to = |source: &SheetId, target: &SheetId, cut: Cut| {
        vec![NewPlace {
            source: named(source, cut.source()),
            target: named(target, cut.target()),
        }]
    };
    let cells_of = |sheet_id| workbook.sheet_with_id(sheet_id).map(|sheet| sheet.cells);

    match moved {
        Change::Shift { sheet, shift } => list.moved_cells.extend(match *shift {
            Shift::Lines(edit) => shifted(sheet, edit, cells_of(sheet)),
            Shift::Part(part) => {
                let pushed = cells_of(sheet).and_then(|cells| cells_not_left_alone(cells, part));
                shifted(sheet, part.shift(), pushed)
            }
            Shift::Cut(cut) => cut_from_to(sheet, sheet, cut),
        }),
        Change::CutToSheet {
            source,
            target,
            cut,
        } => list.moved_cells.extend(cut_from_to(source, target, *cut)),
        Change::Permute(sort) => {
            let areas = sort.areas().into_iter();
            let sorted = areas.map(|area| named(sort.sheet_id(), area));
            list.written_cells.extend(sorted);
        }

        Change::Cells { .. }
        | Change::ScatteredCells { .. }
        | Change::FollowedFormulas { .. }
        | Change::ClearCells(_)
        | Change::Styles { .. }
        | Change::Document(_)
        | Change::FollowedObjects(_) => {}
    }
}

fn reference(cells: &SheetArea, workbook: &impl UndoableWorkbook) -> A1Reference {
    let sheet = workbook.sheet_with_id(&cells.sheet_id);
    A1Reference::new(sheet.as_ref().map(|found| found.name.as_str()), cells.area)
}
