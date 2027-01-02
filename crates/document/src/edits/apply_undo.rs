//! Takes back what a person did, or does it again, where the locks allow it.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;

use sheetwrite_base::{Area, Cut, LineShift, Shift};

use crate::address::A1Reference;
use crate::area_index::AreaIndex;
use crate::block_area::cells_that_shift;
use crate::change::edit_part::{is_joined_when_equal, EditPart, InPlaceChange};
use crate::change::{on_sheet, CellChange, ChangeRefusal, MoveChange, NoRoom};
use crate::document::without_cells::RuledCells;
use crate::document::DocumentChanges;
use crate::edits::apply::{changed_since, OnRefusedCell, Permissions};
use crate::edits::locks::allowed_change::AllowedUndo;
use crate::edits::locks::closed_cells::Asked;
use crate::edits::locks::opened_cells::LocksOfUndo;
use crate::edits::plan::PlannedList;
use crate::edits::problems::{
    beside_others, change_problem, changed_by_other, nothing_left_to_undo, object_read_by_other,
    partly_gone, read_by_other, redo_is_outdated, torn_by_other,
};
use crate::edits::result::{EditResult, NewPlace};
use crate::edits::workbook::{EditedSheet, UndoList, UndoableWorkbook};
use crate::ids::{ObjectScope, SheetId};
use crate::merge::MergeArea;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::cells_of_object;
use crate::problem::{Problem, ProblemCode};
use crate::record::options;
use crate::sheet_area::SheetArea;
use crate::undo_step::already_closed::AlreadyClosed;
use crate::undo_step::undo::UndoPart;
use crate::undo_step::when_made::WhenMade;
use crate::undo_step::{
    can_cover_cells, cells_outside, each_once, places_after, places_before, without_covered,
    LeftOfStep, PartsLeft, UndoStep,
};
use crate::undo_steps::others_cells::OthersCells;
use crate::version::Version;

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

options! {
    UndoOptions {
        on_refused_cell: OnRefusedCell = "onRefusedCell",
        /// For this call, besides those of the workbook.
        permissions: Permissions = "permissions",
        /// Refuses to undo when the workbook has changed since this version.
        expected_version: Option<Version> = "expectedVersion",
    }
}

impl Default for UndoOptions {
    fn default() -> Self {
        Self {
            on_refused_cell: OnRefusedCell::RejectBatch,
            permissions: Permissions::default(),
            expected_version: None,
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
    let version_before = workbook.version();
    let mut list = PlannedList::default();
    if let Some(problem) = changed_since(options.expected_version, &workbook) {
        list.refuse(problem);
        workbook.take_back();
        return (EditResult::new(list, version_before), StepAfter::Kept);
    }

    let made = make_left_of(step, &mut workbook, options, &mut list);
    let finished = match made {
        Ok(Some(left_out)) => match workbook.name_columns_by_headers() {
            Ok(()) => workbook
                .finish(UndoList::Added)
                .map(|edit| (edit, StepAfter::Made { left_out }))
                .map_err(|refusal| (refusal, None)),
            Err(refusal) => {
                workbook.take_back();
                Err((refusal, None))
            }
        },
        // Others wrote or closed all of its cells.
        Ok(None) => {
            workbook.take_back();
            return (EditResult::new(list, version_before), StepAfter::Dropped);
        }
        Err(NotMade::Closed(after)) => {
            workbook.take_back();
            return (EditResult::new(list, version_before), after);
        }
        Err(NotMade::Refused(refusal)) => {
            let place = place_of_object_in_the_way(&refusal, &workbook);
            workbook.take_back();
            Err((refusal, place))
        }
    };

    match finished {
        Ok((edit, after)) => (EditResult::finished(list, edit), after),
        Err((refusal, place)) => {
            let after = if can_work_later(&refusal) {
                StepAfter::Kept
            } else {
                StepAfter::Dropped
            };
            let problem = change_problem(refusal);
            list.refuse(match place {
                Some(cells) => problem.at(cells),
                None => problem,
            });
            (EditResult::new(list, version_before), after)
        }
    }
}

/// Such as the cells that somebody else has merged where a merge of mine would come back.
fn place_of_object_in_the_way(
    refusal: &ChangeRefusal,
    workbook: &impl UndoableWorkbook,
) -> Option<A1Reference> {
    let ChangeRefusal::Document(crate::DocumentRefusal::Object(object)) = refusal else {
        return None;
    };
    let cells = workbook.cells_of_object(object.object()?);
    Some(reference(cells.first()?, workbook))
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
    let left = left_beside_others(step, workbook, list)?;
    let kept = left.beside_others.iter();
    let warnings = kept.filter_map(|what| beside_others(what, workbook));
    list.problems.extend(warnings.map(Problem::as_warning));
    let mut not_coming_back = not_coming_back(&left, workbook);
    let is_told = !not_coming_back.cells.is_empty() || !left.beside_others.is_empty();
    if left.parts.is_empty() && !is_told {
        list.problems.push(nothing_left_to_undo().as_warning());
        return Ok(None);
    }

    let mut parts = left.parts.iter();
    let is_whole = parts.any(|own| is_one_whole(&own.part, workbook));
    let is_skipping = !is_whole && options.on_refused_cell == OnRefusedCell::Skip;
    let MadeParts {
        held_by,
        covered,
        left_out,
        stopped,
        written,
        has_made_any,
    } = make_parts(left, is_whole, workbook, options, list)?;
    if has_made_any {
        list.note_change();
    }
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

/// The parts that can still be made, or why what others did since holds the whole step.
fn left_beside_others(
    step: &UndoStep,
    workbook: &impl UndoableWorkbook,
    list: &mut PlannedList,
) -> Result<PartsLeft, NotMade> {
    if step.is_outdated_redo() {
        list.refuse(redo_is_outdated());
        return Err(NotMade::Closed(StepAfter::Dropped));
    }

    let left = step.left(workbook.all_names(), &|formula, place, renamed| {
        workbook.with_new_names(formula, place, renamed)
    });
    let held = match left.map_err(ChangeRefusal::from)? {
        LeftOfStep::Parts(parts) => {
            let readers = readers_of_removed(&parts, workbook);
            if readers.is_empty() {
                return Ok(parts);
            }
            readers
        }
        LeftOfStep::Torn(cells) => problems_of(&cells, workbook, torn_by_other),
        LeftOfStep::HeldSheet(sheet_id) => {
            let sheet = workbook.sheet_with_id(&sheet_id);
            let held = sheet.and_then(|own| changed_by_other(&own, &[own.whole]));
            held.into_iter().collect()
        }
    };

    list.refuse_all(held);
    Err(NotMade::Closed(StepAfter::Dropped))
}

/// Whether a part of it alone would be wrong: cells in other places, or the values of a merge
/// that stays. A table counts only when it comes, goes or gets another area.
fn is_one_whole(part: &EditPart, workbook: &impl UndoableWorkbook) -> bool {
    let area_of = |object: &DocumentObject| {
        if let DocumentObject::Table(table) = object {
            Some(table.area)
        } else {
            None
        }
    };
    let changes_shape = |key: &ObjectKey, after: Option<&DocumentObject>| {
        if key.object_type == ObjectType::Table {
            let held = workbook.object(key);
            return held.as_ref().and_then(area_of) != after.and_then(area_of);
        }
        key.object_type == ObjectType::Merge
    };

    part.moves_cells()
        || part.in_place().any(|change| match change {
            InPlaceChange::Cells(_) => false,
            InPlaceChange::Objects(changes) | InPlaceChange::FollowedObjects(changes) => {
                let mut objects = changes.objects.iter();
                let mut patches = changes.patches.iter();
                objects.any(|(key, after)| changes_shape(key, after))
                    || patches.any(|patch| changes_shape(&patch.key(), Some(patch.whole())))
            }
        })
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
        let objects = workbook.objects_now(&followed.iter().collect::<Vec<_>>());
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

/// An undo only gives an object back what the edit had taken from it. If it would take cells
/// away, others have moved the object, and it stays where they have it. Returns these places.
#[inline(never)]
fn without_objects_moved_by_others(
    own: &mut UndoPart,
    workbook: &impl UndoableWorkbook,
) -> Vec<SheetArea> {
    let mut left_out = Vec::new();
    let UndoPart { part, when_made } = own;
    let Some(moved) = part.moved() else {
        return left_out;
    };
    let mut stay = BTreeSet::new();
    let mut rules: Vec<(ObjectKey, AreaIndex)> = Vec::new();
    for (key, object) in part.followed_objects() {
        let cells = workbook.cells_of_object(&key);
        // It still is where the edit had left it.
        if when_made.cells_of(&key) == cells {
            continue;
        }
        let now = places_after(&[moved], cells);
        let coming = object.map_or_else(Vec::new, |own| cells_of_object(&key, own));
        let lost = coming.iter().fold(now.clone(), cells_outside);
        if lost.is_empty() {
            continue;
        }

        // Where two rules had become one, each gets its own cells back.
        if is_joined_when_equal(&key) {
            let is_alike = |own: &ObjectKey| own.is_in(&key.scope, key.object_type);
            let known = rules.iter().position(|(own, _)| is_alike(own));
            let place = known.unwrap_or_else(|| {
                let alike = part.followed_objects().filter(|(own, _)| is_alike(own));
                let areas = alike.filter_map(|(own, rule)| Some(cells_of_object(&own, rule?)));
                let index = areas.flatten().map(|cells| cells.area).collect();
                rules.push((key.clone(), index));
                rules.len() - 1
            });
            let (_, coming_back) = &rules[place];
            let is_given_back = |own: &SheetArea| {
                let others: Vec<_> = coming_back.meeting(own.area).collect();
                let sheet = ObjectScope::Sheet(own.sheet_id.clone());
                key.scope == sheet && own.area.without_all(&others).is_empty()
            };
            if lost.iter().all(is_given_back) {
                continue;
            }
        }
        stay.insert(key);
        left_out.extend(now);
    }
    part.leave_out_followed(|key| stay.contains(key));
    left_out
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
        let of_step = parts.flat_map(|own| own.part.changed_objects());
        let keys = of_step.chain(left.others_objects.iter().cloned());
        let merges = keys.filter(|key| key.object_type == ObjectType::Merge);
        Self {
            known: merges.collect(),
            older: FollowedMerges::new(),
            coming_back: FollowedMerges::new(),
        }
    }

    /// Asked before the move is made.
    #[inline(never)]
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
    #[inline(never)]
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
#[inline(never)]
fn make_parts(
    left: PartsLeft,
    is_whole: bool,
    workbook: &mut impl UndoableWorkbook,
    options: &UndoOptions,
    list: &mut PlannedList,
) -> Result<MadeParts, NotMade> {
    let merges = MergesOfStep::new(&left);
    let theirs = left.others_objects.iter();
    let covering = theirs
        .clone()
        .filter(|key| can_cover_cells(key))
        .cloned()
        .collect();
    let mut staying = left.objects_with_their_fields;
    staying.extend(theirs.cloned());
    let places_before_undo = cells_of_each(&staying, workbook);
    let mut step = StepBeingMade {
        theirs: left.others_objects,
        staying,
        covering,
        has_met_others: left.has_met_others,
        is_whole,
        merges,
        moves: Vec::new(),
        locks: LocksOfUndo::default(),
        all: MadeParts {
            held_by: left.held_by,
            ..MadeParts::default()
        },
    };
    for own in left.parts {
        if step.make_part(own, workbook, options, list)?.is_break() {
            break;
        }
    }

    let (mut locks, mut all) = (step.locks, step.all);
    if all.stopped.is_empty() && all.held_by.is_empty() {
        all.stopped
            .extend(locks.finish(workbook, &options.permissions));
    }

    // Each of two objects can fit by itself where both together don't.
    let both = places_before_undo
        .into_iter()
        .zip(cells_of_each(&step.staying, workbook));
    let gone = both.filter(|(_, now)| now.is_empty());
    all.held_by.extend(gone.flat_map(|(before, _)| before));

    step.merges.add_lost(&step.moves, workbook, &mut all);
    Ok(all)
}

/// The parts of a step are made one after the other, the last one that was made first.
struct StepBeingMade {
    /// What others have made or moved since.
    theirs: Vec<ObjectKey>,
    /// Those, and the ones in which they have changed something. All must still be there
    /// afterwards, and nothing may come back onto the cells of their rules.
    staying: Vec<ObjectKey>,
    /// Those of them that can hide what a cell holds.
    covering: Vec<ObjectKey>,
    has_met_others: bool,
    is_whole: bool,
    merges: MergesOfStep,
    /// The moves that are made already.
    moves: Vec<MoveChange>,
    locks: LocksOfUndo,
    all: MadeParts,
}

impl StepBeingMade {
    /// Breaks when the parts after this one aren't to be made.
    #[inline(never)]
    fn make_part(
        &mut self,
        mut own: UndoPart,
        workbook: &mut impl UndoableWorkbook,
        options: &UndoOptions,
        list: &mut PlannedList,
    ) -> Result<ControlFlow<()>, NotMade> {
        let Self { merges, all, .. } = self;
        let has_met_others = self.has_met_others;
        let stay = has_met_others.then(|| without_objects_moved_by_others(&mut own, workbook));
        // Only what others have made or changed is looked up through them.
        let moved = own.part.moved().filter(|_| has_met_others).cloned();
        if let Some(own_move) = &moved {
            let holding = workbook.objects_that_hold(&self.theirs, own_move);
            all.held_by.extend(places_before(&self.moves, holding));
            merges.add_older(own_move, self.moves.len(), workbook);
        }
        let covered = |made| workbook.covered_cells(&self.covering, made);
        let [before, mut after] = [None, moved.as_ref()].map(covered);
        if has_met_others {
            let hiding = under_merges(&own.part, workbook);
            after.extend(own.when_made.without_hidden(hiding));
        }
        let mut part = without_covered(own.part, before, after, &mut all.covered)
            .map_err(ChangeRefusal::from)?;
        all.covered
            .extend(leave_out_ruled_cells(&mut part, &self.staying, workbook)?);
        all.covered.extend(stay.into_iter().flatten());
        let moves_before = self.moves.len();
        self.moves.extend(moved);
        if part.is_empty() {
            return Ok(ControlFlow::Continue(()));
        }

        self.locks.reach(&own.when_made);
        let asked = Asked::for_undo(&options.permissions, own.when_made.closed());
        let undone = AllowedUndo::ask(part, workbook, &asked)?;
        all.left_out.extend(undone.left_out);
        all.stopped.extend(undone.problems);
        if self.is_whole && !all.stopped.is_empty() {
            return Ok(ControlFlow::Break(()));
        }
        let Some(allowed) = undone.allowed else {
            return Ok(ControlFlow::Continue(()));
        };

        list_made(&allowed, workbook, list, &mut all.written);
        if has_met_others {
            add_merges(&mut merges.coming_back, allowed.part(), moves_before);
        }
        match self.locks.make(allowed, workbook, &options.permissions) {
            Ok(None) => {
                all.has_made_any = true;
                Ok(ControlFlow::Continue(()))
            }
            Ok(Some(opened)) => {
                all.stopped.push(opened);
                Ok(ControlFlow::Break(()))
            }
            Err(_) if !all.held_by.is_empty() => Ok(ControlFlow::Break(())),
            Err(refusal) => Err(refusal.into()),
        }
    }
}

/// Of a name, the cells that it stands for: without them it reads `#REF!`.
fn cells_of_each(keys: &[ObjectKey], workbook: &impl UndoableWorkbook) -> Vec<Vec<SheetArea>> {
    let places = keys.iter().map(|key| {
        if key.object_type != ObjectType::DefinedName {
            return workbook.cells_of_object(key);
        }
        let held = workbook.object(key);
        if let Some(DocumentObject::DefinedName(name)) = &held {
            name.target.cells().cloned().into_iter().collect()
        } else {
            Vec::new()
        }
    });
    places.collect()
}

fn cells_ruled_by(theirs: &[ObjectKey], workbook: &impl UndoableWorkbook) -> Vec<RuledCells> {
    let rules = theirs
        .iter()
        .filter(|key| key.object_type == ObjectType::ValidationRule);
    rules
        .map(|key| RuledCells {
            rule: key.clone(),
            cells: workbook.cells_of_object(key),
        })
        .collect()
}

/// A validation rule of the part comes back without the cells that somebody else's rule has
/// afterwards: the part can take some of them from that rule itself. Returns them.
#[inline(never)]
fn leave_out_ruled_cells(
    part: &mut EditPart,
    theirs: &[ObjectKey],
    workbook: &impl UndoableWorkbook,
) -> Result<Vec<SheetArea>, ChangeRefusal> {
    let ruled = cells_ruled_by(theirs, workbook);
    if ruled.is_empty() {
        return Ok(Vec::new());
    }

    let after_move = part.moved().map(|moved| {
        let rules = ruled.iter().map(|own| RuledCells {
            rule: own.rule.clone(),
            cells: places_after(&[moved], own.cells.clone()),
        });
        rules.collect()
    });
    let mut left_out = Vec::new();
    for (changes, mut ruled) in part
        .in_place_lists()
        .zip([ruled, after_move.unwrap_or_default()])
    {
        for own in &mut ruled {
            let objects = changes.iter().filter_map(InPlaceChange::as_objects);
            let mut places = objects.filter_map(|change| change.place_of(&own.rule));
            if let Some(place) = places.next_back() {
                own.cells = place;
            }
        }
        for change in changes.iter_mut() {
            if let InPlaceChange::Objects(own) | InPlaceChange::FollowedObjects(own) = change {
                let cells = own
                    .leave_out_ruled_cells(&ruled, workbook.formula_references())
                    .map_err(|refusal| ChangeRefusal::Document(refusal.into()))?;
                left_out.extend(cells);
            }
        }
        changes.retain(|change| !change.as_objects().is_some_and(DocumentChanges::is_empty));
    }
    Ok(left_out)
}

/// The cells of each merge, and how many moves of the step were made before it was there.
type FollowedMerges = BTreeMap<ObjectKey, (usize, Vec<SheetArea>)>;

fn add_merges(merges: &mut FollowedMerges, part: &EditPart, moves_before: usize) {
    for (changes, moves_before) in part.around_move().into_iter().zip(moves_before..) {
        for own in changes.iter().filter_map(InPlaceChange::as_objects) {
            add_merges_of(merges, &own.objects_before(), moves_before);
        }
    }
}

fn add_merges_of(merges: &mut FollowedMerges, objects: &ObjectChanges, moves_before: usize) {
    let changed = objects.iter();
    for (key, object) in changed.filter(|(key, _)| key.object_type == ObjectType::Merge) {
        if let Some(merge) = object {
            let cells = cells_of_object(key, merge);
            merges.insert(key.clone(), (moves_before, cells));
        } else {
            merges.remove(key);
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

/// What others have made since that reads a sheet which the step would take away. What I made
/// later is undone by now.
fn readers_of_removed(left: &PartsLeft, workbook: &impl UndoableWorkbook) -> Vec<Problem> {
    let own = left.others_objects.iter();
    let theirs: Vec<_> = own
        .chain(&left.objects_with_their_fields)
        .cloned()
        .collect();

    let mut problems = Vec::new();
    for sheet_id in &left.removed_sheets {
        let Some(removed) = workbook.sheet_with_id(sheet_id) else {
            continue;
        };

        let mut cells = workbook.formulas_that_read(sheet_id, &left.others_cells);
        let objects = workbook.objects_that_read(sheet_id, &theirs);
        let places: Vec<_> = objects
            .iter()
            .map(|key| workbook.cells_of_object(key))
            .collect();
        if places.iter().any(Vec::is_empty) {
            problems.push(object_read_by_other(&removed.name));
        }
        cells.extend(places.into_iter().flatten());
        problems.extend(problems_of(&each_once(cells), workbook, |sheet, areas| {
            read_by_other(sheet, areas, &removed.name)
        }));
    }
    problems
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
#[inline(never)]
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
