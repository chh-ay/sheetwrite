//! Takes back what a person did, or does it again, where the locks allow it.

use sheetwrite_base::place::Area;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use crate::address::sheet_area::SheetArea;
use crate::address::A1Reference;
use crate::cells::block_area::cells_that_shift;
use crate::document::ids::SheetId;
use crate::edit::change::edit_part::EditPart;
use crate::edit::change::edit_part::InPlaceChange;
use crate::edit::change::on_sheet;
use crate::edit::change::CellChange;
use crate::edit::change::ChangeRefusal;
use crate::edit::change::MoveChange;
use crate::edit::change::NoRoom;
use crate::edit::edits::allowed_change::AllowedUndo;
use crate::edit::edits::apply::changed_since;
use crate::edit::edits::apply::OnRefusedCell;
use crate::edit::edits::apply::Permissions;
use crate::edit::edits::closed_cells::Asked;
use crate::edit::edits::plan::PlannedList;
use crate::edit::edits::problems::change_problem;
use crate::edit::edits::problems::changed_by_other;
use crate::edit::edits::problems::nothing_left_to_undo;
use crate::edit::edits::problems::torn_by_other;
use crate::edit::edits::result::EditResult;
use crate::edit::edits::result::NewPlace;
use crate::edit::edits::workbook::EditedSheet;
use crate::edit::edits::workbook::UndoList;
use crate::edit::edits::workbook::UndoableWorkbook;
use crate::edit::undo_step::undo::UndoPart;
use crate::edit::undo_step::LeftOfStep;
use crate::edit::undo_step::UndoStep;
use crate::edit::undo_steps::others_cells::OthersCells;
use crate::problem::{Problem, ProblemCode};
use crate::record::record;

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

/// Leaves out what somebody else wrote since, and what somebody has closed since. A step that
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
        Ok(Some(left_out)) => workbook
            .finish(UndoList::Added)
            .map(|revision| (revision, StepAfter::Made { left_out })),
        // Others wrote or closed all of its cells.
        Ok(None) => {
            workbook.take_back();
            return (EditResult::new(list, revision_before), StepAfter::Dropped);
        }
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
        Ok((revision, after)) => (EditResult::new(list, revision), after),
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

/// The closed cells that an undo left out.
type LeftOut = Vec<SheetArea>;

/// Returns `None` when nothing was left to make.
///
/// It waits as a whole until everything that a lock reads is loaded, also when closed cells are
/// left out: the cells that wait would have no step any more.
///
/// Each part is asked when the ones before it are made: their cells can hold what a lock of
/// the next part reads.
fn make_left_of(
    step: &UndoStep,
    workbook: &mut impl UndoableWorkbook,
    options: &UndoOptions,
    list: &mut PlannedList,
) -> Result<Option<LeftOut>, NotMade> {
    if step.is_empty() {
        list.problems.push(nothing_left_to_undo().as_warning());
        return Ok(None);
    }
    let left = step.left().map_err(ChangeRefusal::from)?;
    let (parts, others) = match left {
        LeftOfStep::Parts { parts, others } => (parts, others),
        LeftOfStep::HeldBy(cells) => {
            list.refuse_all(problems_of(&[cells], workbook, changed_by_other));
            return Err(NotMade::Closed(StepAfter::Dropped));
        }
        LeftOfStep::Torn(cells) => {
            list.refuse_all(problems_of(&cells, workbook, torn_by_other));
            return Err(NotMade::Closed(StepAfter::Dropped));
        }
    };
    let warnings = problems_of(&others, workbook, changed_by_other).into_iter();
    list.problems.extend(warnings.map(Problem::as_warning));

    let is_whole = parts.iter().any(|own| own.part.moves_cells());
    let is_skipping = !is_whole && options.on_refused_cell == OnRefusedCell::Skip;
    let mut left_out = Vec::new();
    let mut stopped = Vec::new();
    let mut has_made_any = false;
    let mut written = OthersCells::default();
    for UndoPart {
        part,
        already_closed,
    } in parts
    {
        let asked = Asked::for_undo(&options.permissions, &already_closed);
        let undone = AllowedUndo::ask(part, workbook, &asked)?;
        left_out.extend(undone.left_out);
        stopped.extend(undone.problems);
        if is_whole && !stopped.is_empty() {
            break;
        }
        if let Some(allowed) = undone.allowed {
            // When a cell is refused, the rest is only made to ask about all of them. Then
            // it's taken back.
            list_made(&allowed, workbook, list, &mut written);
            workbook.make_undo(allowed)?;
            has_made_any = true;
        }
    }

    let is_unknown = |problem: &Problem| problem.code == ProblemCode::NotLoaded;
    let is_unjudged = stopped.iter().any(is_unknown);
    if stopped.is_empty() || (is_skipping && !is_unjudged) {
        let warnings = stopped.into_iter().map(Problem::as_warning);
        list.problems.extend(warnings);
        let references = written.areas().into_iter();
        list.written_cells = references
            .map(|cells| reference(&cells, workbook))
            .collect();
        return Ok(has_made_any.then_some(left_out));
    }

    let can_work_later = (has_made_any && !is_whole) || is_unjudged;
    list.forget_changes();
    list.refuse_all(stopped);
    Err(NotMade::Closed(if can_work_later {
        StepAfter::Kept
    } else {
        StepAfter::Dropped
    }))
}

/// What the part writes and moves, as an edit reports it. What only comes back beside a move
/// isn't named.
fn list_made(
    allowed: &AllowedUndo,
    workbook: &impl UndoableWorkbook,
    list: &mut PlannedList,
    written: &mut OthersCells,
) {
    match allowed.part() {
        EditPart::Move(own) => list_moves(&own.moved, workbook, list, written),
        EditPart::InPlace(changes) => {
            let cells = changes.iter().filter_map(|change| match change {
                InPlaceChange::Cells(CellChange::FollowedFormulas { .. })
                | InPlaceChange::Objects(_) => None,
                InPlaceChange::Cells(cells) => Some(cells),
            });

            for cells in cells {
                for area in cells.written_areas() {
                    written.add(cells.sheet_id().clone(), area);
                }
            }

            if changes
                .iter()
                .any(|change| matches!(change, InPlaceChange::Objects(_)))
            {
                list.add_unnamed_change();
            }
        }
    }
}

/// Nobody has judged the step yet: its cells aren't loaded, or edits have to be saved
/// first. Making room for the others would only put a newer step in front of it.
const fn can_work_later(refusal: &ChangeRefusal) -> bool {
    match refusal {
        ChangeRefusal::NotLoaded(_) | ChangeRefusal::NoRoom(NoRoom::UnsavedCells { .. }) => true,
        ChangeRefusal::NoRoom(NoRoom::Formulas | NoRoom::FarCell | NoRoom::Memory)
        | ChangeRefusal::NoSuchSheet(_)
        | ChangeRefusal::OutsideSheet(_)
        | ChangeRefusal::Document(_)
        | ChangeRefusal::NotMadeHere
        | ChangeRefusal::Fault(_) => false,
    }
}

/// One problem for each sheet, so that a table that somebody filled is one of them. Never empty
/// for cells: a sheet can be gone.
fn problems_of(
    cells: &[SheetArea],
    workbook: &impl UndoableWorkbook,
    problem: impl Fn(&EditedSheet, &[Area]) -> Option<Problem>,
) -> Vec<Problem> {
    let by_sheet = cells.chunk_by(|one, next| one.sheet_id == next.sheet_id);
    let problems = by_sheet.filter_map(|on_sheet| {
        let Some(sheet) = workbook.sheet_with_id(&on_sheet.first()?.sheet_id) else {
            return Some(nothing_left_to_undo());
        };
        let areas: Vec<_> = on_sheet.iter().map(|cells| cells.area).collect();
        problem(&sheet, &areas)
    });
    problems.collect()
}

/// As an edit names what it moves and sorts.
fn list_moves(
    moved: &MoveChange,
    workbook: &impl UndoableWorkbook,
    list: &mut PlannedList,
    written: &mut OthersCells,
) {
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

    match moved {
        MoveChange::Shift { sheet, shift } => list.add_moves(match *shift {
            Shift::Lines(edit) => {
                let found = workbook.sheet_with_id(sheet);
                shifted(sheet, edit, found.map(|own| own.stored))
            }
            Shift::Part(part) => {
                let found = workbook.sheet_with_id(sheet);
                let pushed = found.and_then(|own| cells_that_shift(own.cells_for(part), part));
                shifted(sheet, part.shift(), pushed)
            }
            Shift::Cut(cut) => cut_from_to(sheet, sheet, cut),
        }),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => list.add_moves(cut_from_to(source, target, *cut)),
        MoveChange::Permute(sort) => {
            for area in sort.areas() {
                written.add(sort.sheet_id().clone(), area);
            }
        }
    }
}

fn reference(cells: &SheetArea, workbook: &impl UndoableWorkbook) -> A1Reference {
    let sheet = workbook.sheet_with_id(&cells.sheet_id);
    A1Reference::new(sheet.as_ref().map(|found| found.name.as_str()), cells.area)
}
