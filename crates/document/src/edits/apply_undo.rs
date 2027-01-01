//! Takes back what a person did, or does it again, where the locks allow it.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{Area, Cut, LineShift, Shift};

use crate::address::A1Reference;
use crate::block_area::cells_that_shift;
use crate::change::edit_part::{is_joined_when_equal, EditPart, InPlaceChange};
use crate::change::{on_sheet, CellChange, ChangeRefusal, MoveChange, NoRoom};
use crate::edits::apply::{changed_since, OnRefusedCell, Permissions};
use crate::edits::locks::allowed_change::AllowedUndo;
use crate::edits::locks::closed_cells::Asked;
use crate::edits::locks::opened_cells::LocksOfUndo;
use crate::edits::plan::PlannedList;
use crate::edits::problems::{
    change_problem, changed_by_other, nothing_left_to_undo, partly_gone, torn_by_other,
};
use crate::edits::result::{EditResult, NewPlace};
use crate::edits::workbook::{EditedSheet, UndoList, UndoableWorkbook};
use crate::ids::{ObjectScope, SheetId};
use crate::merge::MergeArea;
use crate::object::change::ObjectKey;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::record;
use crate::sheet_area::SheetArea;
use crate::undo_step::already_closed::AlreadyClosed;
use crate::undo_step::undo::UndoPart;
use crate::undo_step::when_made::WhenMade;
use crate::undo_step::{
    can_cover_cells, cells_of_object, cells_outside, each_once, places_after, places_before,
    without_covered, LeftOfStep, PartsLeft, UndoStep,
};
use crate::undo_steps::others_cells::OthersCells;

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
    let left = match step.left().map_err(ChangeRefusal::from)? {
        LeftOfStep::Parts(left) => left,
        LeftOfStep::Torn(cells) => {
            list.refuse_all(problems_of(&cells, workbook, torn_by_other));
            return Err(NotMade::Closed(StepAfter::Dropped));
        }
    };
    let mut not_coming_back = not_coming_back(&left, workbook);
    if left.parts.is_empty() && not_coming_back.cells.is_empty() {
        list.problems.push(nothing_left_to_undo().as_warning());
        return Ok(None);
    }

    let is_whole = left.parts.iter().any(|part| part.part.moves_cells());
    let is_skipping = !is_whole && options.on_refused_cell == OnRefusedCell::Skip;
    let MadeParts {
        held_by,
        covered,
        left_out,
        stopped,
        written,
        has_made_any,
    } = make_parts(left, is_whole, workbook, options, list)?;
    if !held_by.is_empty() {
        list.forget_changes();
        not_coming_back.cells.extend(held_by);
        list.refuse_all(not_coming_back.problems(workbook));
        return Err(NotMade::Closed(StepAfter::Dropped));
    }

    not_coming_back.cells.extend(covered);
    let warnings = not_coming_back.problems(workbook).into_iter();
    list.problems.extend(warnings.map(Problem::as_warning));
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

#[derive(Default)]
struct MadeParts {
    /// What others have there now. If it's anything, all has to be taken back.
    held_by: Vec<SheetArea>,
    /// Cells that a merge or a table of others hides my values from.
    covered: Vec<SheetArea>,
    left_out: LeftOut,
    stopped: Vec<Problem>,
    written: OthersCells,
    has_made_any: bool,
}

impl WhenMade {
    /// Asked right after a part of an edit was made, about what takes that part back.
    #[must_use]
    pub fn right_after(
        closed: AlreadyClosed,
        way_back: &EditPart,
        workbook: &impl UndoableWorkbook,
    ) -> Self {
        let followed: Vec<_> = way_back.followed_objects().map(|(key, _)| key).collect();
        let objects = workbook.objects_now(&followed);
        Self::new(closed, way_back, under_merges(way_back, workbook), objects)
    }
}

/// The cells under merges that the content of the part could come back to: behind its move.
/// Cells that stay in their places are under the same merge as before.
fn under_merges(part: &EditPart, workbook: &impl UndoableWorkbook) -> Vec<SheetArea> {
    match part {
        EditPart::Move(own) if own.brings_content_back() => {
            let merges = workbook.merges_beside(&own.moved);
            workbook.covered_cells(&merges, Some(&own.moved))
        }
        EditPart::Move(_) | EditPart::InPlace(_) => Vec::new(),
    }
}

/// Where the objects are that a redo's move changes, and that aren't any more as the undo left
/// them.
fn changed_objects(own: &UndoPart, workbook: &impl UndoableWorkbook) -> Vec<SheetArea> {
    let followed: Vec<_> = own.part.followed_objects().map(|(key, _)| key).collect();
    let now = workbook.objects_now(&followed);
    let changed = followed
        .into_iter()
        .filter(|key| own.when_made.has_changed(key, &now));
    changed
        .flat_map(|key| {
            own.when_made
                .cells_of(key)
                .into_iter()
                .chain(workbook.cells_of_object(key))
        })
        .collect()
}

/// Where the objects are that a redo would change and others have changed since.
fn changed_by_both(left: &PartsLeft, workbook: &impl UndoableWorkbook) -> Vec<SheetArea> {
    let changed = left.objects.iter().flat_map(|key| {
        // One that is gone has been here.
        let before = left
            .parts
            .iter()
            .flat_map(|own| own.when_made.cells_of(key));
        before.chain(workbook.cells_of_object(key))
    });
    each_once(changed.collect())
}

/// An undo only gives an object back what the edit had taken from it. If it would take cells
/// away, others have moved the object, and it stays where they have it.
fn without_objects_moved_by_others(
    own: &mut UndoPart,
    workbook: &impl UndoableWorkbook,
    left_out: &mut Vec<SheetArea>,
) {
    let UndoPart { part, when_made } = own;
    let Some(moved) = part.moved() else {
        return;
    };
    let mut stay = Vec::new();
    for (key, object) in part.followed_objects() {
        let cells = workbook.cells_of_object(key);
        // It still is where the edit had left it.
        if when_made.cells_of(key) == cells {
            continue;
        }
        let now = places_after(&[moved], cells);
        let without = |cells: Vec<SheetArea>, key: &ObjectKey, object: Option<&DocumentObject>| {
            let coming = object.map_or_else(Vec::new, |own| cells_of_object(key, own));
            coming.iter().fold(cells, cells_outside)
        };
        let mut lost = without(now.clone(), key, object);
        // Where two rules had become one, each gets its own cells back.
        if !lost.is_empty() && is_joined_when_equal(key) {
            let alike = part
                .followed_objects()
                .filter(|(own, _)| own.is_in(&key.scope, key.object_type));
            lost = alike.fold(lost, |rest, (own, object)| without(rest, own, object));
        }
        if !lost.is_empty() {
            stay.push(key.clone());
            left_out.extend(now);
        }
    }
    part.leave_out_followed(|key| stay.contains(key));
}

/// A merge may only go with its cells.
struct MergesOfStep {
    /// Others have made them, or the edit had changed them itself.
    known: BTreeSet<ObjectKey>,
    /// Somebody can have changed them since without naming them, such as by pushing cells.
    older: FollowedMerges,
    coming_back: FollowedMerges,
}

impl MergesOfStep {
    fn new(left: &PartsLeft) -> Self {
        let parts = left.parts.iter().filter(|_| left.has_met_others);
        let of_step = parts.flat_map(|own| own.part.changed_objects().chain(own.when_made.taken()));
        let keys = of_step.chain(&left.others_objects);
        let merges = keys.filter(|key| key.object_type == ObjectType::Merge);
        Self {
            known: merges.cloned().collect(),
            older: FollowedMerges::new(),
            coming_back: FollowedMerges::new(),
        }
    }

    /// Asked before the move is made.
    fn add_older(
        &mut self,
        moved: &MoveChange,
        moves_before: usize,
        workbook: &impl UndoableWorkbook,
    ) {
        for key in workbook.merges_beside(moved) {
            if !self.known.contains(&key) {
                let cells = || (moves_before, workbook.cells_of_object(&key));
                self.older.entry(key.clone()).or_insert_with(cells);
            }
        }
    }

    /// Nobody made room for a merge that comes back, so the rest of the step is made without it.
    fn add_lost(self, moves: &[MoveChange], workbook: &impl UndoableWorkbook, all: &mut MadeParts) {
        for (key, (moves_before, cells)) in self.older {
            let (before, after) = moves.split_at(moves_before);
            if place_of_lost_merge(&key, &cells, after, workbook).is_some() {
                all.held_by.extend(places_before(before, cells));
            }
        }
        for (key, (moves_before, cells)) in self.coming_back {
            let lost = place_of_lost_merge(&key, &cells, &moves[moves_before..], workbook);
            all.covered.extend(lost.into_iter().flatten());
        }
    }
}

/// When something is refused or held, the rest is only made to ask about all of it.
fn make_parts(
    left: PartsLeft,
    is_whole: bool,
    workbook: &mut impl UndoableWorkbook,
    options: &UndoOptions,
    list: &mut PlannedList,
) -> Result<MadeParts, NotMade> {
    let theirs = &left.others_objects;
    let covering: Vec<_> = theirs
        .iter()
        .filter(|key| can_cover_cells(key))
        .cloned()
        .collect();
    let mut merges = MergesOfStep::new(&left);
    let on_cells = |own: &_, keys: &[ObjectKey]| -> Vec<Vec<SheetArea>> {
        let places = |key| UndoableWorkbook::cells_of_object(own, key);
        keys.iter().map(places).collect()
    };
    let theirs_before = on_cells(&*workbook, theirs);

    let mut all = MadeParts::default();
    if left.is_redo {
        all.held_by = changed_by_both(&left, workbook);
    }
    all.held_by.extend(left.held_by);
    let mut moves: Vec<MoveChange> = Vec::new();
    let mut locks = LocksOfUndo::default();
    for mut own in left.parts {
        let mut stay = Vec::new();
        if left.has_met_others && left.is_redo {
            let changed = changed_objects(&own, workbook);
            all.held_by.extend(places_before(&moves, changed));
        } else if left.has_met_others {
            without_objects_moved_by_others(&mut own, workbook, &mut stay);
        }
        // Only what others have made or changed is looked up through them.
        let moved = own.part.moved().filter(|_| left.has_met_others).cloned();
        if let Some(own_move) = &moved {
            let holding = workbook.objects_that_hold(theirs, own_move);
            all.held_by.extend(places_before(&moves, holding));
            merges.add_older(own_move, moves.len(), workbook);
        }
        let covered = |made| workbook.covered_cells(&covering, made);
        let [before, mut after] = [None, moved.as_ref()].map(covered);
        if left.has_met_others {
            let hiding = under_merges(&own.part, workbook);
            after.extend(own.when_made.without_hidden(hiding));
        }
        let part = without_covered(own.part, before, after, &mut all.covered)
            .map_err(ChangeRefusal::from)?;
        all.covered.extend(stay);
        let moves_before = moves.len();
        moves.extend(moved);
        if part.is_empty() {
            continue;
        }

        locks.reach(&own.when_made);
        let asked = Asked::for_undo(&options.permissions, own.when_made.closed());
        let undone = AllowedUndo::ask(part, workbook, &asked)?;
        all.left_out.extend(undone.left_out);
        all.stopped.extend(undone.problems);
        if is_whole && !all.stopped.is_empty() {
            break;
        }
        if let Some(allowed) = undone.allowed {
            list_made(&allowed, workbook, list, &mut all.written);
            if left.has_met_others {
                add_merges(&mut merges.coming_back, allowed.part(), moves_before);
            }
            match locks.make(allowed, workbook, &options.permissions) {
                Ok(None) => all.has_made_any = true,
                Ok(Some(opened)) => {
                    all.stopped.push(opened);
                    break;
                }
                Err(_) if !all.held_by.is_empty() => break,
                Err(refusal) => return Err(refusal.into()),
            }
        }
    }

    if all.stopped.is_empty() && all.held_by.is_empty() {
        all.stopped
            .extend(locks.finish(workbook, &options.permissions));
    }

    // Each of two objects can fit by itself where both together don't.
    let both = theirs_before.into_iter().zip(on_cells(&*workbook, theirs));
    let gone = both.filter(|(_, now)| now.is_empty());
    all.held_by.extend(gone.flat_map(|(before, _)| before));

    merges.add_lost(&moves, workbook, &mut all);
    Ok(all)
}

/// The cells of each merge, and how many moves of the step were made before it was there.
type FollowedMerges = BTreeMap<ObjectKey, (usize, Vec<SheetArea>)>;

fn add_merges(merges: &mut FollowedMerges, part: &EditPart, moves_before: usize) {
    for (changes, moves_before) in part.around_move().into_iter().zip(moves_before..) {
        let changed = changes.iter().filter_map(InPlaceChange::as_objects);
        let objects = changed.flat_map(|own| own.objects.iter());
        for (key, object) in objects.filter(|(key, _)| key.object_type == ObjectType::Merge) {
            if let Some(merge) = object {
                let cells = cells_of_object(key, merge);
                merges.insert(key.clone(), (moves_before, cells));
            } else {
                merges.remove(key);
            }
        }
    }
}

/// Where the merge of these cells has to be after the moves, if it's missing there. It isn't lost
/// when the lines that went left too few of its cells for a merge.
fn place_of_lost_merge(
    key: &ObjectKey,
    cells: &[SheetArea],
    moves: &[MoveChange],
    workbook: &impl UndoableWorkbook,
) -> Option<Vec<SheetArea>> {
    if !workbook.cells_of_object(key).is_empty() {
        return None;
    }

    let after = places_after(moves, cells.to_vec());
    let can_be_merged = match after.as_slice() {
        [] => false,
        [only] => MergeArea::new(only.area).is_some(),
        _ => true,
    };
    // A cut can have taken it to another sheet.
    let is_there = |own: &SheetArea| {
        let on_its_sheet = ObjectKey {
            scope: ObjectScope::Sheet(own.sheet_id.clone()),
            ..key.clone()
        };
        !workbook.cells_of_object(&on_its_sheet).is_empty()
    };
    (can_be_merged && !after.iter().any(is_there)).then_some(after)
}

/// What others have changed, cut or deleted since.
struct NotComingBack {
    cells: Vec<SheetArea>,
    has_gone: bool,
}

fn not_coming_back(left: &PartsLeft, workbook: &impl UndoableWorkbook) -> NotComingBack {
    let mut all = NotComingBack {
        cells: left.cells.clone(),
        has_gone: left.has_gone,
    };
    for key in &left.objects {
        let now = workbook.cells_of_object(key);
        all.has_gone |= now.is_empty();
        all.cells.extend(now);
    }
    all
}

impl NotComingBack {
    fn problems(self, workbook: &impl UndoableWorkbook) -> Vec<Problem> {
        let mut problems = problems_of(&each_once(self.cells), workbook, changed_by_other);
        if self.has_gone {
            problems.push(partly_gone());
        }
        problems
    }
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
                | InPlaceChange::Objects(_)
                | InPlaceChange::FollowedObjects(_) => None,
                InPlaceChange::Cells(cells) => Some(cells),
            });

            for cells in cells {
                for area in cells.written_areas() {
                    written.add(cells.sheet_id().clone(), area);
                }
            }

            if changes.iter().any(|change| change.as_objects().is_some()) {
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
