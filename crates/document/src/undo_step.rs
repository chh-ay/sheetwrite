//! A step that a person can undo or redo, and what others did since.

pub(crate) mod already_closed;
mod marks;
pub(crate) mod saved_names;
pub(crate) mod undo;
pub(crate) mod when_made;

use std::borrow::{Borrow, Cow};
use std::collections::BTreeSet;
use std::rc::Rc;

use sheetwrite_base::{Area, Axis, LineShift, Shift};

use self::marks::{cells_after, each_cell_after, MarkedAreas, MarkedCells, Marks, SharedMarks};
use self::saved_names::{CalledNow, NamesAround, WriteNewNames};
use self::undo::{Undo, UndoPart};
use crate::area_index::AreaIndex;
use crate::block_area::cells_of_lines;
use crate::cell_block::builder::{BlockError, BlockParts};
use crate::change::edit_part::{EditPart, InPlaceChange, MovePart};
use crate::change::passed_edits::{
    brought_back_after, lines_of, moves_cells_out_of_lines, Passing,
};
use crate::change::row_sort::RowSort;
use crate::change::{on_sheet, CellChange, Change, ChangeRefusal, MoveChange};
use crate::document::moved_formulas::pieces_after_move;
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::MadeBy;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::{cells_of_object, for_each_area, references_of, Objects, SavedNames};
use crate::record::ChangedFields;
use crate::sheet_area::SheetArea;
use crate::undo_steps::others_cells::OthersCells;
use crate::version::Version;

/// Nobody can take back what somebody else wrote, so a step knows those cells.
#[derive(Debug)]
pub struct UndoStep {
    /// The one that the first of its edits made. It stays while the step is undone and redone.
    version: Version,
    /// The last one first. Others can write between two edits, so each has its own marks.
    edits: Vec<UndoOfEdit>,
    has_met_others: bool,
    is_redo: bool,
}

/// The marks say where cells are when the turn of this edit comes: before its first part is
/// made. What stands behind a move is looked up through that move.
#[derive(Debug, Default)]
struct UndoOfEdit {
    undo: Undo,
    /// Its formulas have the names from before the edit.
    names: NamesAround,
    others: Marks,
    /// Such as a note that somebody else has put into a row of the edit.
    others_objects: Vec<ObjectKey>,
    /// Objects in which somebody else has changed something, but not where they are.
    objects_with_their_fields: Vec<ObjectKey>,
    /// Those of them that the edit had changed as well.
    changed_by_both: Vec<ObjectKey>,
    /// Cells of the edit that don't come back although nobody wrote there: somebody has cut
    /// them to these places, or it isn't known any more what their formulas would read.
    left_behind: OthersCells,
    /// Somebody else has deleted cells or objects that the edit had changed.
    has_gone: bool,
    /// Cells that the edit moved, once somebody else has changed lines among them or parted
    /// them. They stay where they are, so nothing is left of the edit but the reason.
    torn: OthersCells,
}

/// Somebody else's change as a step sees it: where it is, without its content.
#[derive(Clone, Debug)]
pub enum OthersChange {
    Lines {
        sheet: SheetId,
        edit: LineShift,
    },
    /// Cells that were cut, pushed or sorted. Saved formulas follow them.
    Moved(MoveChange),
    /// Cells that were moved, but it can't be told where from without a newer edit of mine. A
    /// saved formula that reads them stays out.
    Untraced(Rc<OthersCells>),
    Cells {
        cells: Rc<OthersCells>,
        written: BlockParts,
    },
    Object {
        key: ObjectKey,
        /// `None` when it was added, replaced or removed.
        fields: Option<ChangedFields>,
        /// Whether it can be on other cells now.
        has_new_place: bool,
    },
    /// No step knows yet what to do about them.
    TabsOrSettings,
}

/// Changes by others on their way through the steps, from the newest to the oldest.
#[derive(Debug, Default)]
pub struct PassingChanges {
    changes: Vec<OthersChange>,
    shared: SharedMarks,
}

/// What a step can still do beside other people.
#[derive(Debug)]
pub(crate) enum LeftOfStep {
    Parts(PartsLeft),
    /// Somebody else changed lines among these cells, which the step would move.
    Torn(Vec<SheetArea>),
}

#[derive(Debug, Default)]
pub(crate) struct PartsLeft {
    pub parts: Vec<UndoPart>,
    /// What others wrote, where a part would remove or move it: where it is now. The step
    /// can't be made then.
    pub held_by: Vec<SheetArea>,
    /// Those of others. A part that would move one of them can't be made.
    pub others_objects: Vec<ObjectKey>,
    /// With something that others changed in them. A part may move one of them, but not take
    /// it away.
    pub objects_with_their_fields: Vec<ObjectKey>,
    /// Cells that don't come back. Each area once, sheet by sheet.
    pub cells: Vec<SheetArea>,
    /// Objects that don't come back, because others changed them, too.
    pub objects: Vec<ObjectKey>,
    pub has_gone: bool,
    /// Something was made since the step, so merges can stand in its way.
    pub has_met_others: bool,
}

impl From<Vec<OthersChange>> for PassingChanges {
    fn from(changes: Vec<OthersChange>) -> Self {
        Self {
            changes,
            shared: SharedMarks::default(),
        }
    }
}

impl OthersChange {
    #[must_use]
    pub fn cells(areas: impl IntoIterator<Item = SheetArea>) -> Self {
        Self::written(areas, BlockParts::ContentAndStyles)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Cells { cells, .. } if cells.is_empty())
    }

    fn written(areas: impl IntoIterator<Item = SheetArea>, written: BlockParts) -> Self {
        Self::Cells {
            cells: Rc::new(areas.into_iter().collect()),
            written,
        }
    }

    /// A cut or a sort counts as written cells: a step aims at rows and columns, not at
    /// what is in them.
    #[must_use]
    pub fn of(change: &Change) -> Vec<Self> {
        match change {
            Change::Move(MoveChange::Shift {
                sheet,
                shift: Shift::Lines(edit),
            }) => vec![Self::Lines {
                sheet: sheet.clone(),
                edit: *edit,
            }],
            Change::Move(moved) => vec![Self::Moved(moved.clone())],
            Change::Cells(CellChange::FollowedFormulas { .. }) => Vec::new(),
            Change::Cells(cells) => vec![Self::written(change.touched_areas(), cells.parts())],
            Change::Document(changes) => Self::of_document(changes),
        }
    }

    fn of_document(changes: &DocumentChanges) -> Vec<Self> {
        let DocumentChanges {
            tabs,
            settings,
            objects,
            patches,
        } = changes;
        let whole = objects.iter().map(|(key, _)| Self::Object {
            key: key.clone(),
            fields: None,
            has_new_place: true,
        });
        let changed = patches.iter().map(|patch| Self::Object {
            key: patch.key(),
            fields: Some(patch.fields().clone()),
            has_new_place: patch.has_its_place(),
        });
        let mut parts: Vec<_> = whole.chain(changed).collect();
        if !tabs.is_empty() || !settings.is_empty() {
            parts.push(Self::TabsOrSettings);
        }
        parts
    }
}

impl UndoStep {
    #[must_use]
    pub fn new(undo: Undo, version: Version) -> Self {
        let edit = UndoOfEdit {
            undo,
            ..UndoOfEdit::default()
        };
        Self {
            version,
            edits: vec![edit],
            has_met_others: false,
            is_redo: false,
        }
    }

    /// What takes the undo of this step back.
    #[must_use]
    pub fn redo(&self, mut undo_of_undo: Undo) -> Self {
        undo_of_undo.leave_out_what_its_moves_do();
        Self {
            has_met_others: self.has_met_others,
            is_redo: true,
            ..Self::new(undo_of_undo, self.version)
        }
    }

    /// A redo makes its moves, and what they did beside them, as the edit did. That is only
    /// sure when nobody else has changed anything since that edit.
    pub(crate) fn is_outdated_redo(&self) -> bool {
        let mut moves = self.edits.iter().flat_map(UndoOfEdit::moves);
        self.is_redo && self.has_met_others && moves.next().is_some()
    }

    /// For a step of one edit.
    #[must_use]
    pub fn between(mut self, names: NamesAround) -> Self {
        for edit in &mut self.edits {
            edit.names = names.clone();
        }
        self
    }

    #[must_use]
    pub const fn version(&self) -> Version {
        self.version
    }

    /// A later edit belongs to the step. It's taken back first.
    pub fn join(&mut self, later: Self) {
        self.edits.splice(0..0, later.edits);
        self.has_met_others |= later.has_met_others;
    }

    /// Something was made in between. Only then can the step write what is there already.
    #[must_use]
    pub const fn has_met_others(&self) -> bool {
        self.has_met_others
    }

    #[must_use]
    pub fn byte_length(&self) -> usize {
        let edits = self.edits.iter();
        edits
            .map(|edit| edit.undo.byte_length() + edit.left_behind.byte_length())
            .sum()
    }

    /// Fits the step to the workbook after `theirs`, and `theirs` to the step that was made
    /// before this one. It stays in the list when nothing is left of it: else the next undo
    /// would take back an older edit without a word.
    ///
    /// # Errors
    ///
    /// Why it can't be fitted. This step and those before it would write to the wrong places.
    pub fn go_past(
        &mut self,
        theirs: &mut PassingChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), ChangeRefusal> {
        self.has_met_others = true;
        if self.is_outdated_redo() {
            // The steps before it go with it.
            *theirs = PassingChanges::default();
            return Ok(());
        }
        for edit in &mut self.edits {
            edit.go_past(theirs, formulas)?;
        }
        self.edits
            .retain(|edit| !edit.is_empty() || edit.has_to_be_told());
        Ok(())
    }

    /// What its edits did, for steps that have to go past them: as if somebody else had made
    /// them.
    #[must_use]
    pub fn what_stays(&self) -> Vec<OthersChange> {
        let edits = self.edits.iter().rev();
        edits.flat_map(UndoOfEdit::what_stays).collect()
    }

    /// What its edits wrote and others have moved since, where it is once the step is undone.
    #[must_use]
    pub fn moved_by_others(&self) -> OthersChange {
        let left_behind = self.edits.iter().flat_map(|own| own.left_behind.areas());
        OthersChange::cells(left_behind)
    }

    /// Its formulas are written with the names of now.
    pub(crate) fn left(
        &self,
        names_now: SavedNames,
        write: &WriteNewNames<'_>,
    ) -> Result<LeftOfStep, BlockError> {
        let mut now = CalledNow::Saved(names_now);
        let mut all = PartsLeft {
            has_met_others: self.has_met_others,
            ..PartsLeft::default()
        };
        for edit in &self.edits {
            match edit.left()? {
                LeftOfStep::Parts(mut own) => {
                    now = edit.names.write_new_names(&mut own.parts, now, write)?;
                    all.parts.extend(own.parts);
                    all.held_by.extend(own.held_by);
                    all.others_objects.extend(own.others_objects);
                    all.objects_with_their_fields
                        .extend(own.objects_with_their_fields);
                    all.cells.extend(own.cells);
                    all.objects.extend(own.objects);
                    all.has_gone |= own.has_gone;
                }
                torn @ LeftOfStep::Torn(_) => return Ok(torn),
            }
        }

        all.cells = each_once(all.cells);
        Ok(LeftOfStep::Parts(all))
    }
}

impl UndoOfEdit {
    fn is_empty(&self) -> bool {
        self.undo.parts().is_empty() && self.torn.is_empty()
    }

    /// Something of it doesn't come back, whatever else is left.
    const fn has_to_be_told(&self) -> bool {
        self.has_gone || !self.left_behind.is_empty() || !self.changed_by_both.is_empty()
    }

    fn moves(&self) -> impl DoubleEndedIterator<Item = &MovePart> {
        self.undo.parts().iter().filter_map(|own| match &own.part {
            EditPart::Move(moved) => Some(moved),
            EditPart::InPlace(_) => None,
        })
    }

    fn what_stays(&self) -> Vec<OthersChange> {
        let parts = self.undo.parts().iter().rev();
        let changes = parts.flat_map(|own| {
            // A cut keeps what was in its two areas. Nobody has written that: the move says it.
            let moved = own.part.moved().map(MoveChange::moved_areas);
            let of_cut = moved.unwrap_or_default();
            let is_of_cut = move |change: &Change| {
                matches!(change, Change::Cells(cells)
                    if places_of(cells).iter().all(|own| of_cut.contains(own)))
            };
            let all = own.part.clone().into_changes();
            let changes: Vec<_> = all.filter(|own| !is_of_cut(own)).collect();
            changes.into_iter().rev()
        });
        let taken_back = changes.flat_map(|change| OthersChange::of(&change));
        let done = taken_back.map(|part| match part {
            OthersChange::Lines { sheet, edit } => OthersChange::Lines {
                sheet,
                edit: edit.reversed(),
            },
            OthersChange::Moved(moved) => OthersChange::Moved(moved.reversed()),
            OthersChange::Untraced(_)
            | OthersChange::Cells { .. }
            | OthersChange::Object { .. }
            | OthersChange::TabsOrSettings => part,
        });
        // Others have moved these, so they aren't in the parts any more.
        let moves: Vec<_> = self.moves().map(|own| &own.moved).collect();
        let now = places_before(&moves, self.left_behind.areas());
        let moved_since = (!now.is_empty()).then(|| OthersChange::cells(now));
        done.chain(moved_since).collect()
    }

    fn go_past(
        &mut self,
        theirs: &mut PassingChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), ChangeRefusal> {
        let moves_cells = self.moves().next().is_some();
        let mut for_edit_before = Vec::with_capacity(theirs.changes.len());
        for change in &theirs.changes {
            for_edit_before.extend(self.go_past_change(change, &mut theirs.shared, formulas)?);
        }

        // An edit that moves nothing leaves them, and what is shared of them, as they are.
        if moves_cells {
            *theirs = for_edit_before.into();
        }
        Ok(())
    }

    /// Returns the change for the edit that was made before this one, which nobody needs when
    /// this one moves nothing.
    fn go_past_change(
        &mut self,
        change: &OthersChange,
        shared: &mut SharedMarks,
        formulas: &dyn FormulaReferences,
    ) -> Result<Vec<OthersChange>, ChangeRefusal> {
        let moves_cells = self.moves().next().is_some();
        let before = |own: &Self, cells: &OthersCells| {
            moves_cells.then(|| Rc::new(own.after_undo(cells.clone())))
        };

        Ok(match change {
            OthersChange::Lines { sheet, edit } => {
                let earlier = self.go_past_lines(sheet, *edit, formulas)?;
                self.others.follow_lines(sheet, *edit, shared);
                earlier
            }
            OthersChange::Moved(moved) => {
                let earlier = self.go_past_moved(moved, formulas)?;
                let cells: OthersCells = moved.moved_areas().into_iter().collect();
                self.others
                    .add(&Rc::new(cells), BlockParts::ContentAndStyles, shared);
                earlier
            }
            OthersChange::Untraced(cells) => {
                self.leave_out_formulas_that_read(cells, formulas)?;
                let places = before(self, cells).into_iter();
                places.map(OthersChange::Untraced).collect()
            }
            OthersChange::Cells { cells, written } => {
                let places = before(self, cells).into_iter();
                if written.has_content() {
                    // What they have written stays, so there is nothing to name.
                    _ = self.leave_out_repairs(cells)?;
                }
                self.others.add(cells, *written, shared);
                places
                    .map(|own| OthersChange::Cells {
                        cells: own,
                        written: *written,
                    })
                    .collect()
            }
            OthersChange::Object {
                key,
                fields,
                has_new_place,
            } => {
                if self.undo.leave_out(key, fields.as_ref()) {
                    self.changed_by_both.push(key.clone());
                }
                let known = if *has_new_place {
                    &mut self.others_objects
                } else {
                    &mut self.objects_with_their_fields
                };
                if !known.contains(key) {
                    known.push(key.clone());
                }
                vec![change.clone()]
            }
            OthersChange::TabsOrSettings => return Err(ChangeRefusal::NotMadeHere),
        })
    }

    /// Returns the move for the edit that was made before this one.
    #[inline(never)]
    fn go_past_moved(
        &mut self,
        moved: &MoveChange,
        formulas: &dyn FormulaReferences,
    ) -> Result<Vec<OthersChange>, BlockError> {
        // A step that moves cells itself is held by what others move.
        let has_moves = self.moves().next().is_some();
        let taken_along = if has_moves {
            Vec::new()
        } else {
            self.leave_out_moved_cells(moved)?
        };

        let mut passing = Passing::new(vec![Change::Move(moved.clone())]);
        let traced = has_moves.then(|| (self.undo.clone(), self.has_gone));
        self.pass_parts(&mut passing, formulas)?;
        if let (true, Some((undo, has_gone))) = (passing.has_lost_track, traced) {
            self.undo = undo;
            self.has_gone = has_gone;
            let cells: OthersCells = moved.moved_areas().into_iter().collect();
            let repairs = self.leave_out_repairs(&cells)?;
            self.name_after_undo(cells_taken_along(repairs, moved));
            self.leave_out_formulas_that_read(&cells, formulas)?;
            let earlier = Rc::new(self.after_undo(cells));
            return Ok(vec![
                OthersChange::Untraced(Rc::clone(&earlier)),
                OthersChange::Cells {
                    cells: earlier,
                    written: BlockParts::ContentAndStyles,
                },
            ]);
        }

        let mut earlier = Vec::with_capacity(passing.earlier.len());
        for change in passing.earlier {
            if let Change::Move(moved) = change {
                self.follow_left_behind(&moved);
                earlier.push(OthersChange::Moved(moved));
            }
        }
        self.name_after_undo(taken_along);
        Ok(earlier)
    }

    /// Without the cells of this edit that somebody takes to another place with what it wrote
    /// there. Returns where they are then. This edit moves nothing itself.
    #[inline(never)]
    fn leave_out_moved_cells(&mut self, moved: &MoveChange) -> Result<Vec<SheetArea>, BlockError> {
        let theirs = MarkedAreas::of(&[&moved.moved_areas().into_iter().collect()]);
        let back = moved.reversed();
        let mut now = Vec::new();
        let mut parts = std::mem::take(&mut self.undo).into_parts();
        for changes in parts.iter_mut().flat_map(|own| own.part.in_place_lists()) {
            let all = std::mem::take(changes);
            *changes = without_moved_cells(all, &theirs, [moved, &back], &mut now)?;
        }
        parts.retain(|own| !own.part.is_empty());
        self.undo = Undo::new(parts);
        Ok(now)
    }

    /// A cell of them that goes has no place to name any more, but it doesn't come back either.
    fn follow_left_behind(&mut self, moved: &MoveChange) {
        if self.left_behind.is_empty() {
            return;
        }
        if let Some(gone) = cells_wiped_by(moved) {
            let mut places = self.left_behind.on_sheet(&gone.sheet_id);
            self.has_gone |= places.any(|own| own.intersects(gone.area));
        }
        self.left_behind = cells_after(moved, self.left_behind.areas());
    }

    /// Cells of the workbook as it is now that stay as they are.
    fn name_after_undo(&mut self, cells: Vec<SheetArea>) {
        let places = self.after_undo(cells.into_iter().collect());
        for SheetArea { sheet_id, area } in places.areas() {
            self.left_behind.add(sheet_id, area);
        }
    }

    fn has_repairs_in(&self, theirs: &MarkedAreas) -> bool {
        let mut moves: Vec<&MoveChange> = Vec::new();
        let mut lists = self.undo.parts().iter().flat_map(|own| {
            let [before, after] = own.part.around_move();
            [(None, before), (own.part.moved(), after)]
        });
        lists.any(|(passed, changes)| {
            moves.extend(passed);
            let repairs = changes.iter().filter(|change| change.is_repair());
            let places = repairs.filter_map(InPlaceChange::as_cells).map(places_of);
            let mut now = places.flat_map(|own| places_before(&moves, own));
            now.any(|own| theirs.has_any_in(&own.sheet_id, own.area))
        })
    }

    /// Without the formulas in these cells that had only followed my moves. Returns where they
    /// are, before anything of this edit is undone.
    #[inline(never)]
    fn leave_out_repairs(&mut self, cells: &OthersCells) -> Result<Vec<SheetArea>, BlockError> {
        if !self.undo.has_repairs() {
            return Ok(Vec::new());
        }
        let theirs = MarkedAreas::of(&[cells]);
        if !self.has_repairs_in(&theirs) {
            return Ok(Vec::new());
        }
        let mut left_out = Vec::new();
        let mut parts = std::mem::take(&mut self.undo).into_parts();
        let mut moves: Vec<MoveChange> = Vec::new();
        for own in &mut parts {
            let own_move = own.part.moved().cloned();
            // What stands before the move of the part, then what stands after it.
            for (changes, passed) in own.part.in_place_lists().zip([None, own_move]) {
                moves.extend(passed);
                let all = std::mem::take(changes);
                let (left, met) = without_repairs_in(all, &theirs, &moves)?;
                *changes = left;
                left_out.extend(met);
            }
        }
        parts.retain(|own| !own.part.is_empty());
        self.undo = Undo::new(parts);
        Ok(left_out)
    }

    fn pass_parts(
        &mut self,
        passing: &mut Passing,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), BlockError> {
        let mut left = Vec::with_capacity(self.undo.parts().len());
        for own in self.undo.parts() {
            left.extend(part_after(own, passing, &mut self.has_gone, formulas)?);
        }
        self.undo = Undo::new(left);
        Ok(())
    }

    #[inline(never)]
    fn leave_out_formulas_that_read(
        &mut self,
        cells: &OthersCells,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), BlockError> {
        let mut read = MarkedAreas::of(&[cells]);
        let mut parts = Vec::with_capacity(self.undo.parts().len());
        for UndoPart { part, when_made } in self.undo.parts() {
            let left_behind = &mut self.left_behind;
            let rest = match part {
                EditPart::InPlace(changes) => {
                    EditPart::InPlace(without_readers(changes, &read, left_behind, formulas)?)
                }
                EditPart::Move(own) => {
                    let before = without_readers(&own.before, &read, left_behind, formulas)?;
                    read = read.after(&own.moved);
                    EditPart::Move(MovePart {
                        before,
                        moved: own.moved.clone(),
                        after: without_readers(&own.after, &read, left_behind, formulas)?,
                    })
                }
            };
            if !rest.is_empty() {
                parts.push(UndoPart {
                    part: rest,
                    when_made: when_made.clone(),
                });
            }
        }
        self.undo = Undo::new(parts);
        Ok(())
    }

    /// Returns the lines for the edit that was made before this one. Like the others marked so,
    /// inside its one caller it made a function too large for browsers to optimize.
    #[inline(never)]
    fn go_past_lines(
        &mut self,
        sheet: &SheetId,
        edit: LineShift,
        formulas: &dyn FormulaReferences,
    ) -> Result<Vec<OthersChange>, BlockError> {
        let theirs = Change::Move(MoveChange::Shift {
            sheet: sheet.clone(),
            shift: Shift::Lines(edit),
        });
        let must_be_whole = self.moves().any(|own| moves_cells_out_of_lines(&own.moved));
        let can_be_torn =
            must_be_whole || self.moves().any(|own| moved_lines(&own.moved).is_some());
        let before = can_be_torn.then(|| self.undo.clone());
        let mut passing = Passing::new(vec![theirs.clone()]);
        self.pass_parts(&mut passing, formulas)?;

        let torn = before.filter(|_| passing.is_parted || (must_be_whole && passing.is_shortened));
        let earlier = if let Some(before) = torn {
            self.undo = before;
            let moved = self.moved_cells();
            self.torn = places_after_all(self.torn.areas().into_iter().chain(moved), sheet, edit);
            let mut done = self.what_stays();
            done.extend(OthersChange::of(&theirs));
            self.undo = Undo::default();
            if let Some(moved) = theirs.as_move() {
                self.follow_left_behind(moved);
            }
            done
        } else {
            self.torn.follow_lines(sheet, &[edit]);
            // These places are the ones after the undo.
            let moves = passing.earlier.iter().filter_map(Change::as_move);
            moves.for_each(|moved| self.follow_left_behind(moved));
            passing.earlier.iter().flat_map(OthersChange::of).collect()
        };

        Ok(earlier)
    }

    /// Where the cells are now that the moves put in another place.
    fn moved_cells(&self) -> Vec<SheetArea> {
        let mut before: Vec<&MoveChange> = Vec::new();
        let mut cells = Vec::new();
        for MovePart { moved, .. } in self.moves() {
            let own = moved.moved_areas().into_iter().chain(moved_lines(moved));
            cells.extend(places_before(&before, own.collect()));
            before.push(moved);
        }
        cells
    }

    /// Where places of the workbook as it is now are once this edit is undone.
    fn after_undo(&self, places: OthersCells) -> OthersCells {
        self.moves().fold(places, |so_far, own| {
            cells_after(&own.moved, so_far.areas())
        })
    }

    fn left(&self) -> Result<LeftOfStep, BlockError> {
        if !self.torn.is_empty() {
            return Ok(LeftOfStep::Torn(self.torn.areas()));
        }

        let mut theirs = self.others.all();
        let mut left = PartsLeft {
            others_objects: self.others_objects.clone(),
            objects_with_their_fields: self.objects_with_their_fields.clone(),
            cells: self.left_behind.areas(),
            objects: self.changed_by_both.clone(),
            has_gone: self.has_gone,
            ..PartsLeft::default()
        };
        let mut moves = Vec::new();
        for own in self.undo.parts() {
            let [before, after] = own.part.around_move();
            let hidden = hidden_by_merges(before, &theirs);
            left.held_by.extend(places_before(&moves, hidden));
            if let Some(moved) = own.part.moved() {
                let held = held_by(&theirs, moved);
                left.held_by.extend(places_before(&moves, held));
                moves.push(moved);
            }
            // Somebody's format counts, too: on a protected sheet it can lock a cell.
            let by_others = |cells: &SheetArea| -> Vec<Area> {
                let content = theirs.content.among(cells);
                content.chain(theirs.styles.among(cells)).collect()
            };
            let mut when_made = own.when_made.clone();
            when_made.forget_own_move(by_others);
            when_made.note_written_since(&theirs.content);
            let part = left_of(&own.part, &mut theirs, &mut left.cells)?;
            let hidden = hidden_by_merges(after, &theirs);
            left.held_by.extend(places_before(&moves, hidden));
            if !part.is_empty() {
                left.parts.push(UndoPart { part, when_made });
            }
        }

        Ok(LeftOfStep::Parts(left))
    }
}

/// Sheet by sheet.
pub(crate) fn each_once(cells: Vec<SheetArea>) -> Vec<SheetArea> {
    let all: OthersCells = cells.into_iter().collect();
    all.areas()
}

/// Where cells were before these moves.
pub(crate) fn places_before(
    moves: &[impl Borrow<MoveChange>],
    cells: Vec<SheetArea>,
) -> Vec<SheetArea> {
    moves.iter().rev().fold(cells, |after, moved| {
        cells_after(&moved.borrow().reversed(), after).areas()
    })
}

/// Where cells are after these moves.
pub(crate) fn places_after(
    moves: &[impl Borrow<MoveChange>],
    cells: Vec<SheetArea>,
) -> Vec<SheetArea> {
    let mut after = cells;
    for moved in moves {
        after = cells_after(moved.borrow(), after).areas();
    }
    after
}

/// The part without content in cells that somebody's merge hides, or that are the header of
/// their table. `before` and `after` are those cells on each side of its move.
#[inline(never)]
pub(crate) fn without_covered(
    part: EditPart,
    before: Vec<SheetArea>,
    after: Vec<SheetArea>,
    left_out: &mut Vec<SheetArea>,
) -> Result<EditPart, BlockError> {
    if before.is_empty() && after.is_empty() && left_out.is_empty() {
        return Ok(part);
    }

    let covered = |cells: Vec<SheetArea>| MarkedCells {
        content: MarkedAreas::of(&[&cells.into_iter().collect()]),
        styles: MarkedAreas::default(),
    };
    Ok(match part {
        EditPart::InPlace(changes) => {
            EditPart::InPlace(without(&changes, &covered(before), left_out)?)
        }
        EditPart::Move(own) => {
            let first = without(&own.before, &covered(before), left_out)?;
            // Nothing stays in cells that the move takes away.
            *left_out = places_after(&[&own.moved], std::mem::take(left_out));
            EditPart::Move(MovePart {
                before: first,
                moved: own.moved,
                after: without(&own.after, &covered(after), left_out)?,
            })
        }
    })
}

pub(crate) fn cells_outside(cells: Vec<SheetArea>, gone: &SheetArea) -> Vec<SheetArea> {
    let mut left = Vec::with_capacity(cells.len());
    for own in cells {
        if own.sheet_id == gone.sheet_id {
            let rest = own.area.without(gone.area).into_iter();
            left.extend(rest.map(|area| on_sheet(&own.sheet_id, area)));
        } else {
            left.push(own);
        }
    }
    left
}

/// The merges that the move can change or that cells behind it can come back to, each once.
#[must_use]
pub fn merges_beside(objects: &Objects, moved: &MoveChange) -> Vec<ObjectKey> {
    let beside = moved.cells_beside().into_iter();
    let keys = beside.flat_map(|SheetArea { sheet_id, area }| {
        let scope = ObjectScope::Sheet(sheet_id);
        let met = objects
            .meeting(&scope, ObjectType::Merge, &[area])
            .into_iter();
        met.map(|merge| ObjectKey::of(merge, &scope))
            .collect::<Vec<_>>()
    });
    let each_once: BTreeSet<_> = keys.collect();
    each_once.into_iter().collect()
}

/// A merge hides cells, a table has a header, and neither lets a merge into its cells.
pub(crate) const fn can_cover_cells(key: &ObjectKey) -> bool {
    matches!(key.object_type, ObjectType::Merge | ObjectType::Table)
}

/// Cells of others where a value of mine would be hidden or would rename a column: everything
/// under a merge but its first cell, and the header of a table. As they are after the move.
#[must_use]
pub fn covered_cells(
    objects: &Objects,
    theirs: &[ObjectKey],
    moved: Option<&MoveChange>,
    formulas: &dyn FormulaReferences,
) -> Vec<SheetArea> {
    let moved_cells = moved.and_then(|own| Some(own.as_moved_cells()?.made_by(MadeBy::Undo)));
    let mut covered = Vec::new();
    for key in theirs {
        let (ObjectScope::Sheet(sheet), Some(now)) = (&key.scope, objects.object(key)) else {
            continue;
        };
        let after = moved_cells.as_ref().and_then(|own| {
            let references = references_of(now, formulas);
            let pieces = pieces_after_move(now, &key.scope, own, references, formulas);
            // `objects_that_hold` holds the undo for the same refusal.
            pieces.ok()?
        });
        let object = after
            .as_ref()
            .and_then(|own| own.only_one_on_own_sheet())
            .unwrap_or(now);
        let areas = if let DocumentObject::Merge(merge) = object {
            let area = merge.area.area();
            area.without(Area::new(area.first(), area.first()))
        } else if let DocumentObject::Table(table) = object {
            table.header_area().into_iter().collect()
        } else {
            continue;
        };
        covered.extend(areas.into_iter().map(|area| on_sheet(sheet, area)));
    }
    covered
}

/// The part without what others wrote. `theirs` goes past its move.
fn left_of(
    part: &EditPart,
    theirs: &mut MarkedCells,
    left_out: &mut Vec<SheetArea>,
) -> Result<EditPart, BlockError> {
    let own = match part {
        EditPart::InPlace(changes) => {
            return Ok(EditPart::InPlace(without(changes, theirs, left_out)?));
        }
        EditPart::Move(own) => own,
    };

    let before = without(&own.before, theirs, left_out)?;
    *theirs = theirs.after(&own.moved);
    Ok(EditPart::Move(MovePart {
        before,
        moved: own.moved.clone(),
        after: without(&own.after, theirs, left_out)?,
    }))
}

/// Somebody's format doesn't keep a content from coming back, nor the other way round.
fn without(
    changes: &[InPlaceChange],
    theirs: &MarkedCells,
    left_out: &mut Vec<SheetArea>,
) -> Result<Vec<InPlaceChange>, BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        let Some(cells) = change.as_cells() else {
            left.push(change.clone());
            continue;
        };
        // A repair has left the step already if somebody has written there.
        if matches!(cells, CellChange::FollowedFormulas { .. }) {
            left.push(change.clone());
            continue;
        }
        let areas = cells.written_areas().into_iter();
        let places: Vec<_> = areas.map(|area| on_sheet(cells.sheet_id(), area)).collect();
        let among = |marked: &MarkedAreas, is_written: bool| -> Vec<Area> {
            let own = places.iter().filter(|_| is_written);
            own.flat_map(|place| marked.among(place)).collect()
        };
        let content = among(&theirs.content, cells.parts().has_content());
        let styles = among(&theirs.styles, cells.parts().has_styles());
        if content.is_empty() && styles.is_empty() {
            left.push(change.clone());
            continue;
        }

        for written in cells.split() {
            let taken = if written.parts().has_content() {
                &content
            } else {
                &styles
            };
            let rest = written.without(taken)?;
            left.extend(rest.changes.into_iter().map(InPlaceChange::from));
            let skipped = taken.iter();
            left_out.extend(skipped.map(|&area| on_sheet(written.sheet_id(), area)));
        }
    }
    Ok(left)
}

/// What others wrote under a merge that comes back. Nobody would see it there any more, and
/// formulas would still count it.
fn hidden_by_merges(changes: &[InPlaceChange], theirs: &MarkedCells) -> Vec<SheetArea> {
    let mut hidden = Vec::new();
    for own in changes.iter().filter_map(InPlaceChange::as_objects) {
        for (key, object) in own.objects_before().iter() {
            let (ObjectScope::Sheet(sheet), Some(DocumentObject::Merge(merge))) =
                (&key.scope, object)
            else {
                continue;
            };
            let area = merge.area.area();
            for covered in area.without(Area::new(area.first(), area.first())) {
                let cells = on_sheet(sheet, covered);
                let written = theirs.content.among(&cells);
                hidden.extend(written.map(|area| on_sheet(sheet, area)));
            }
        }
    }
    hidden
}

/// What others wrote isn't removed, and in cut or pushed cells it isn't moved either: it would
/// land where they never put it. A sort takes it along with the rows that they put it on.
fn held_by(theirs: &MarkedCells, moved: &MoveChange) -> Vec<SheetArea> {
    let moved_cells = match moved {
        MoveChange::Permute(_) => Vec::new(),
        // Empty for whole lines.
        MoveChange::Shift { .. } | MoveChange::CutToSheet { .. } => moved.moved_areas(),
    };
    let wiped = cells_wiped_by(moved).into_iter();
    let held = wiped.chain(moved_cells).flat_map(|cells| {
        let all = [&theirs.content, &theirs.styles].into_iter();
        let areas: Vec<_> = all.flat_map(|marked| marked.among(&cells)).collect();
        areas
            .into_iter()
            .map(move |area| on_sheet(&cells.sheet_id, area))
    });
    each_once(held.collect())
}

/// Their objects that a part of an undo would remove, tear apart or move, with their areas now.
/// Whole lines may shorten one. A sort takes them along with their rows.
#[inline(never)]
#[must_use]
pub fn objects_that_hold(
    objects: &Objects,
    theirs: &[ObjectKey],
    moved: &MoveChange,
    formulas: &dyn FormulaReferences,
) -> Vec<SheetArea> {
    let Some(moved_cells) = moved.as_moved_cells().map(|own| own.made_by(MadeBy::Undo)) else {
        return Vec::new();
    };
    let is_whole_lines = matches!(
        moved,
        MoveChange::Shift {
            shift: Shift::Lines(_),
            ..
        }
    );

    let wiped = cells_wiped_by(moved);
    let is_wiped = |own: &SheetArea| {
        wiped.as_ref().is_some_and(|gone| {
            let is_met = if is_whole_lines {
                // An area may get shorter, but none of a list may vanish without a word.
                gone.area.covers(own.area)
            } else {
                // A rule of mine that comes back with the cells would take theirs away.
                gone.area.intersects(own.area)
            };
            is_met && gone.sheet_id == own.sheet_id
        })
    };

    let mut held = Vec::new();
    for key in theirs {
        let Some(object) = objects.object(key) else {
            continue;
        };
        let references = references_of(object, formulas);
        let after = pieces_after_move(object, &key.scope, &moved_cells, references, formulas);
        let now = cells_of_object(key, object);
        let stays = match after {
            Ok(None) => true,
            Ok(Some(pieces)) => pieces
                .only_one_on_own_sheet()
                .is_some_and(|after| is_whole_lines || have_same_cells(after, object)),
            Err(_) => false,
        };
        if !stays || now.iter().any(is_wiped) {
            held.extend(now);
        }
    }
    held
}

fn places_of(cells: &CellChange) -> Vec<SheetArea> {
    let areas = cells.written_areas().into_iter();
    areas.map(|area| on_sheet(cells.sheet_id(), area)).collect()
}

/// The cells of whole lines that go to another place.
fn moved_lines(moved: &MoveChange) -> Option<SheetArea> {
    let MoveChange::Shift {
        sheet,
        shift: Shift::Lines(LineShift::Move(lines)),
    } = moved
    else {
        return None;
    };
    Some(on_sheet(sheet, cells_of_lines(lines.from())?))
}

/// Where cells land that somebody cuts or pushes aside.
fn cells_taken_along(cells: Vec<SheetArea>, moved: &MoveChange) -> Vec<SheetArea> {
    let (source, target, cut) = match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => (sheet, sheet, cut),
        MoveChange::CutToSheet {
            source,
            target,
            cut,
        } => (source, target, cut),
        MoveChange::Shift { .. } | MoveChange::Permute(_) => {
            return cells_after(moved, cells).areas();
        }
    };
    let on_source = cells.iter().filter(|own| own.sheet_id == *source);
    let landed = on_source.filter_map(|own| cut.moved_part(own.area));
    landed.map(|area| on_sheet(target, area)).collect()
}

/// The changes without the formulas that followed a move and are now among the cells of
/// `theirs`, and where those are before `moves`, after which the changes are made.
fn without_repairs_in(
    changes: Vec<InPlaceChange>,
    theirs: &MarkedAreas,
    moves: &[MoveChange],
) -> Result<(Vec<InPlaceChange>, Vec<SheetArea>), BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    let mut left_out = Vec::new();
    for change in changes {
        let Some(cells @ CellChange::FollowedFormulas { .. }) = change.as_cells() else {
            left.push(change);
            continue;
        };
        let mut met = Vec::new();
        for own in places_before(moves, places_of(cells)) {
            let areas = theirs.among(&own);
            met.extend(areas.map(|area| on_sheet(&own.sheet_id, area)));
        }
        if met.is_empty() {
            left.push(change);
            continue;
        }

        let gone = places_after(moves, met.clone()).into_iter();
        let rest = cells.without(&gone.map(|own| own.area).collect::<Vec<_>>())?;
        left.extend(rest.changes.into_iter().map(InPlaceChange::from));
        left_out.extend(met);
    }
    Ok((left, left_out))
}

/// The changes without formulas that read these cells, and without repairing a formula that is
/// among them. Each of them is named. How a cell looks comes back.
fn without_readers(
    changes: &[InPlaceChange],
    read: &MarkedAreas,
    named: &mut OthersCells,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<InPlaceChange>, BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        let Some(cells) = change.as_cells() else {
            left.push(change.clone());
            continue;
        };
        let is_read = |sheet: &SheetId, area| read.has_any_in(sheet, area);
        let mut readers = cells.cells_that_read(&is_read, formulas);
        if matches!(cells, CellChange::FollowedFormulas { .. }) {
            let places = places_of(cells);
            readers.extend(places.iter().flat_map(|own| read.among(own)));
        }
        if readers.is_empty() {
            left.push(change.clone());
            continue;
        }

        for written in cells.split() {
            if written.parts().has_content() {
                let rest = written.without(&readers)?;
                left.extend(rest.changes.into_iter().map(InPlaceChange::from));
            } else {
                left.push(written.into());
            }
        }
        // Also a formula that nobody wrote since: it stays as the edit left it, such as `#REF!`.
        for area in readers {
            named.add(cells.sheet_id().clone(), area);
        }
    }
    Ok(left)
}

/// Leaves out the cells among `theirs` that the move takes along, and adds where they are then.
fn without_moved_cells(
    changes: Vec<InPlaceChange>,
    theirs: &MarkedAreas,
    [moved, back]: [&MoveChange; 2],
    now: &mut Vec<SheetArea>,
) -> Result<Vec<InPlaceChange>, BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        let Some(cells) = change.as_cells() else {
            left.push(change);
            continue;
        };
        let met = places_of(cells).into_iter().flat_map(|own| {
            let areas: Vec<_> = theirs.among(&own).collect();
            areas
                .into_iter()
                .map(move |area| on_sheet(&own.sheet_id, area))
        });
        // What is pasted over or deleted has no place then, and its old one is named.
        let after = cells_taken_along(met.collect(), moved);
        if after.is_empty() {
            left.push(change);
            continue;
        }
        let from = cells_taken_along(after.clone(), back).into_iter();
        let rest = cells.without(&from.map(|own| own.area).collect::<Vec<_>>())?;
        left.extend(rest.changes.into_iter().map(InPlaceChange::from));
        now.extend(after);
    }
    Ok(left)
}

/// [`places_after`], exact also for a sort of many rows.
pub(crate) fn each_place_after(moves: &[&MoveChange], cells: Vec<SheetArea>) -> Vec<SheetArea> {
    let mut after = cells;
    for moved in moves {
        after = each_cell_after(moved, after).areas();
    }
    after
}

/// What is in these cells before a move is gone after it. Each kind of move has to say here
/// what it removes or pastes over.
fn cells_wiped_by(moved: &MoveChange) -> Option<SheetArea> {
    match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Cut(cut),
        } => Some(on_sheet(sheet, cut.target())),
        MoveChange::CutToSheet { target, cut, .. } => Some(on_sheet(target, cut.target())),
        MoveChange::Shift { .. } => moved.deleted_cells(),
        MoveChange::Permute(_) => None,
    }
}

/// What is left of the part once `passing` was made before it. More than one when somebody has
/// parted the lines that it moves.
fn part_after(
    own: &UndoPart,
    passing: &mut Passing,
    has_gone: &mut bool,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<UndoPart>, BlockError> {
    let mut when_made = own.when_made.clone();
    when_made.objects = objects_after_all(when_made.objects, passing, formulas)?;
    for (sheet, edit) in passing.earlier.iter().filter_map(lines_of) {
        when_made.follow_lines(sheet, edit);
    }

    let moving = match &own.part {
        EditPart::InPlace(changes) => {
            let part = EditPart::InPlace(in_place_after(changes, passing, has_gone, formulas)?);
            let left = (!part.is_empty()).then_some(UndoPart { part, when_made });
            return Ok(left.into_iter().collect());
        }
        EditPart::Move(moving) => moving,
    };

    let before = in_place_after(&moving.before, passing, has_gone, formulas)?;
    let was_shortened = std::mem::take(&mut passing.is_shortened);
    passing.gap = std::mem::take(&mut when_made.gap);
    let moves = passing.pass(Change::Move(moving.moved.clone()), formulas)?;
    when_made.gap = std::mem::take(&mut passing.gap);
    *has_gone |= passing.is_shortened && moved_lines(&moving.moved).is_some();
    passing.is_shortened |= was_shortened;
    for (sheet, edit) in passing.earlier.iter().filter_map(lines_of) {
        when_made.follow_lines_behind_move(sheet, edit);
    }
    let mut parts: Vec<UndoPart> = Vec::with_capacity(moves.len());
    for change in moves {
        let Change::Move(moved) = change else {
            unreachable!("a move stays a move")
        };
        let when_next_made = {
            let mut next = when_made.clone();
            if let MoveChange::Shift {
                sheet,
                shift: Shift::Lines(edit),
            } = &moved
            {
                next.follow_lines(sheet, *edit);
            }
            next
        };
        parts.push(UndoPart {
            part: EditPart::Move(MovePart {
                before: Vec::new(),
                moved,
                after: Vec::new(),
            }),
            when_made: std::mem::replace(&mut when_made, when_next_made),
        });
    }
    if parts.is_empty() {
        return Ok(parts);
    }

    *has_gone |= has_objects_beside_other_rows(moving, &passing.earlier);
    let behind = behind_sorts(&moving.after, &passing.earlier, formulas)?;
    let after = in_place_after(&behind, passing, has_gone, formulas)?;
    if let Some(EditPart::Move(first)) = parts.first_mut().map(|own| &mut own.part) {
        first.before = before;
    }
    if let Some(EditPart::Move(last)) = parts.last_mut().map(|own| &mut own.part) {
        last.after = after;
    }
    Ok(parts)
}

/// Whether a note or a rule comes back with a column into rows that others have sorted. Only
/// cells go to their own rows, so it can be beside another one.
fn has_objects_beside_other_rows(moving: &MovePart, earlier: &[Change]) -> bool {
    let MoveChange::Shift {
        sheet,
        shift: Shift::Lines(LineShift::Insert(inserted)),
    } = &moving.moved
    else {
        return false;
    };
    let sorts = earlier.iter().filter_map(|change| match change {
        Change::Move(MoveChange::Permute(sort)) if sort.sheet_id() == sheet => Some(sort),
        Change::Move(_) | Change::Cells(_) | Change::Document(_) => None,
    });
    let sorted: Vec<Area> = sorts.flat_map(RowSort::areas).collect();
    if sorted.is_empty() {
        return false;
    }

    let mut is_beside = false;
    let brought_back = moving.after.iter().filter_map(InPlaceChange::as_objects);
    for (_, object) in brought_back.flat_map(|changes| changes.objects.iter()) {
        let Some(own) = object else {
            continue;
        };
        for_each_area(own, &mut |area| {
            let comes_back = inserted.covers(area.lines(inserted.axis()));
            let holds_all = |rows: &Area| area.lines(Axis::Row).covers(rows.lines(Axis::Row));
            let mut met = sorted.iter().filter(|rows| rows.intersects(area));
            is_beside |= comes_back && met.any(|rows| !holds_all(rows));
        });
    }
    is_beside
}

/// What a move brings back, once others have sorted rows that it comes back into: each cell is
/// beside its own row again.
fn behind_sorts<'c>(
    brought_back: &'c [InPlaceChange],
    earlier: &[Change],
    formulas: &dyn FormulaReferences,
) -> Result<Cow<'c, [InPlaceChange]>, BlockError> {
    let mut now = Cow::Borrowed(brought_back);
    for change in earlier {
        let Change::Move(MoveChange::Permute(sort)) = change else {
            continue;
        };
        let mut after = Vec::with_capacity(now.len());
        for own in now.iter() {
            let moved = own
                .as_cells()
                .map(|cells| brought_back_after(cells, sort, formulas));
            match moved.transpose()?.flatten() {
                Some(cells) => after.extend(cells.into_iter().map(InPlaceChange::from)),
                None => after.push(own.clone()),
            }
        }
        now = Cow::Owned(after);
    }
    Ok(now)
}

/// The objects after everything that `passing` has before the part, without those that it
/// doesn't leave or move whole: what such an object is to be can't be told any more.
fn objects_after_all(
    objects: ObjectChanges,
    passing: &Passing,
    formulas: &dyn FormulaReferences,
) -> Result<ObjectChanges, BlockError> {
    let mut left = objects;
    for change in &passing.earlier {
        if let Change::Move(moved) = change {
            left.retain(|key, object| {
                let areas = object.as_ref().map(|own| cells_of_object(key, own));
                areas.is_none_or(|own| leaves_whole(moved, &own))
            });
        }
        if left.is_empty() {
            break;
        }
        let mut beside = Passing::new(vec![change.clone()]);
        let changes = beside.pass(Change::Document(left.into()), formulas)?;
        let mut after = changes.into_iter().filter_map(|change| match change {
            Change::Document(own) => Some(own.objects),
            Change::Cells(_) | Change::Move(_) => None,
        });
        left = after.next().unwrap_or_default();
    }
    Ok(left)
}

/// Whether the move leaves each of these areas where it is, or moves all of it as one.
fn leaves_whole(moved: &MoveChange, areas: &[SheetArea]) -> bool {
    let theirs = moved.moved_areas();
    areas.iter().all(|own| match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Lines(edit),
        } => *sheet != own.sheet_id || edit.leaves_whole(own.area),
        MoveChange::Shift { .. } | MoveChange::CutToSheet { .. } | MoveChange::Permute(_) => {
            !theirs
                .iter()
                .any(|at| at.sheet_id == own.sheet_id && at.area.intersects(own.area))
        }
    })
}

fn in_place_after(
    changes: &[InPlaceChange],
    passing: &mut Passing,
    has_gone: &mut bool,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<InPlaceChange>, BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        let was_shortened = std::mem::take(&mut passing.is_shortened);
        let parts = passing.pass(change.clone().into(), formulas)?;
        // Nobody wrote a formula that only follows a move.
        let is_followed = matches!(change.as_cells(), Some(CellChange::FollowedFormulas { .. }));
        let are_followed_objects = matches!(change, InPlaceChange::FollowedObjects(_));
        *has_gone |= passing.is_shortened && !is_followed;
        passing.is_shortened |= was_shortened;

        for part in parts {
            match part {
                Change::Cells(cells) => left.push(cells.into()),
                Change::Document(changes) if are_followed_objects => {
                    left.push(InPlaceChange::FollowedObjects(changes));
                }
                Change::Document(changes) => left.push(changes.into()),
                Change::Move(_) => unreachable!("a change in place stays in place"),
            }
        }
    }
    Ok(left)
}

/// Cells whose lines somebody else has changed, after that change.
fn places_after_all(
    cells: impl IntoIterator<Item = SheetArea>,
    sheet: &SheetId,
    edit: LineShift,
) -> OthersCells {
    let mut places: OthersCells = cells.into_iter().collect();
    places.follow_lines(sheet, &[edit]);
    places
}

/// A move can cut the same cells into other areas, and list them in another order.
fn have_same_cells(left: &DocumentObject, right: &DocumentObject) -> bool {
    let [own, other] = [left, right].map(|object| {
        let mut areas = Vec::new();
        for_each_area(object, &mut |area| areas.push(area));
        areas
    });
    let covers = |all: &[Area], some: &[Area]| {
        let index: AreaIndex = all.iter().copied().collect();
        some.iter().all(|area| {
            let near: Vec<_> = index.meeting(*area).collect();
            area.without_all(&near).is_empty()
        })
    };

    own == other || (covers(&own, &other) && covers(&other, &own))
}

#[cfg(test)]
mod tests;
