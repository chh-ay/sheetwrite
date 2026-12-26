//! A step that a person can undo or redo, and what others did since.

pub(crate) mod already_closed;
mod marks;
pub(crate) mod undo;

use std::rc::Rc;

use sheetwrite_base::{Area, LineShift, Shift};

use self::marks::{cells_after, objects_after, MarkedCells, Marks, SharedMarks};
use self::undo::{Undo, UndoPart};
use crate::block_area::cells_of_lines;
use crate::cell_block::builder::BlockError;
use crate::change::edit_part::{EditPart, InPlaceChange, MovePart};
use crate::change::passed_edits::{lines_of, moves_cells_out_of_lines, Passing};
use crate::change::{on_sheet, CellChange, Change, ChangeRefusal, MoveChange};
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::DocumentObject;
use crate::objects::for_each_area;
use crate::record::ChangedFields;
use crate::sheet_area::SheetArea;
use crate::undo_steps::others_cells::OthersCells;

/// Nobody can take back what somebody else wrote, so a step knows those cells.
#[derive(Debug, Default)]
pub struct UndoStep {
    /// The local revision that the first of its edits made. It stays while the step is undone
    /// and redone.
    revision: u32,
    /// The last one first. Others can write between two edits, so each has its own marks.
    edits: Vec<UndoOfEdit>,
}

/// The marks say where cells are when the turn of this edit comes: before its first part is
/// made. What stands behind a move is looked up through that move.
#[derive(Debug, Default)]
struct UndoOfEdit {
    undo: Undo,
    others: Marks,
    /// Such as a note that somebody else has put into a row of the edit.
    others_objects: Vec<(ObjectKey, OthersCells)>,
    /// Cells that the edit moved out of their lines, once somebody else has changed lines
    /// among them. They stay where they are, so nothing is left of the edit but the reason.
    torn: OthersCells,
}

/// Somebody else's change as a step sees it: where it is, without its content.
#[derive(Clone, Debug)]
pub enum OthersChange {
    Lines {
        sheet: SheetId,
        edit: LineShift,
    },
    Cells(Rc<OthersCells>),
    /// Without cells when it's gone, or on none.
    Object {
        key: ObjectKey,
        /// `None` when it was added, replaced or removed.
        fields: Option<ChangedFields>,
        cells: Vec<SheetArea>,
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
    Parts {
        parts: Vec<UndoPart>,
        /// Left out, because others wrote there since. Each area once, sheet by sheet.
        others: Vec<SheetArea>,
    },
    /// The step would remove or move these cells, which somebody else wrote.
    HeldBy(SheetArea),
    /// Somebody else changed lines among these cells, which the step would move.
    Torn(Vec<SheetArea>),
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
        Self::Cells(Rc::new(areas.into_iter().collect()))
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
            Change::Move(moved) => vec![Self::cells(moved.moved_areas())],
            Change::Cells(CellChange::FollowedFormulas { .. }) => Vec::new(),
            Change::Cells(_) => vec![Self::cells(change.touched_areas())],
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
        let whole = objects.iter().map(|(key, object)| Self::Object {
            key: key.clone(),
            fields: None,
            cells: cells_of_object(key, object),
        });
        let changed = patches.iter().map(|patch| {
            let key = patch.key();
            Self::Object {
                fields: Some(patch.fields().clone()),
                cells: cells_of_object(&key, Some(patch.whole())),
                key,
            }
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
    pub fn new(undo: Undo, revision: u32) -> Self {
        let edit = UndoOfEdit {
            undo,
            ..UndoOfEdit::default()
        };
        Self {
            revision,
            edits: vec![edit],
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u32 {
        self.revision
    }

    /// A later edit belongs to the step. It's taken back first.
    pub fn join(&mut self, later: Self) {
        self.edits.splice(0..0, later.edits);
    }

    /// Others have removed or changed everything that it was about. It stays in the list: else
    /// the next undo would take back an older edit without a word.
    pub(crate) fn is_empty(&self) -> bool {
        self.edits.iter().all(UndoOfEdit::is_empty)
    }

    #[must_use]
    pub fn byte_length(&self) -> usize {
        self.edits.iter().map(|edit| edit.undo.byte_length()).sum()
    }

    /// Fits the step to the workbook after `theirs`, and `theirs` to the step that was made
    /// before this one.
    ///
    /// # Errors
    ///
    /// Why it can't be fitted. This step and those before it would write to the wrong places.
    pub fn go_past(
        &mut self,
        theirs: &mut PassingChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), ChangeRefusal> {
        for edit in &mut self.edits {
            edit.go_past(theirs, formulas)?;
        }
        self.edits.retain(|edit| !edit.is_empty());
        Ok(())
    }

    /// What its edits did, for steps that have to go past them: as if somebody else had made
    /// them.
    #[must_use]
    pub fn what_stays(&self) -> Vec<OthersChange> {
        let edits = self.edits.iter().rev();
        edits.flat_map(UndoOfEdit::what_stays).collect()
    }

    pub(crate) fn left(&self) -> Result<LeftOfStep, BlockError> {
        let mut parts = Vec::new();
        let mut left_out: Vec<SheetArea> = Vec::new();
        for edit in &self.edits {
            match edit.left()? {
                LeftOfStep::Parts {
                    parts: own,
                    others: skipped,
                } => {
                    parts.extend(own);
                    left_out.extend(skipped);
                }
                stays @ (LeftOfStep::HeldBy(_) | LeftOfStep::Torn(_)) => return Ok(stays),
            }
        }

        let each_once: OthersCells = left_out.into_iter().collect();
        Ok(LeftOfStep::Parts {
            parts,
            others: each_once.areas(),
        })
    }
}

impl UndoOfEdit {
    fn is_empty(&self) -> bool {
        self.undo.parts().is_empty() && self.torn.is_empty()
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
            let changes: Vec<_> = own.part.clone().into_changes().collect();
            changes.into_iter().rev()
        });
        let taken_back = changes.flat_map(|change| OthersChange::of(&change));
        let done = taken_back.map(|part| match part {
            OthersChange::Lines { sheet, edit } => OthersChange::Lines {
                sheet,
                edit: edit.reversed(),
            },
            OthersChange::Cells(_) | OthersChange::Object { .. } | OthersChange::TabsOrSettings => {
                part
            }
        });
        done.collect()
    }

    fn go_past(
        &mut self,
        theirs: &mut PassingChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), ChangeRefusal> {
        let moves_cells = self.moves().next().is_some();
        let mut for_edit_before = Vec::with_capacity(theirs.changes.len());
        for change in &theirs.changes {
            match change {
                OthersChange::Lines { sheet, edit } => {
                    let earlier = self.go_past_lines(sheet, *edit, formulas)?;
                    self.others.follow_lines(sheet, *edit, &mut theirs.shared);
                    for_edit_before.extend(earlier);
                }
                OthersChange::Cells(cells) => {
                    let moved =
                        moves_cells.then(|| self.after_undo((**cells).clone(), cells_after));
                    for_edit_before.extend(moved.map(|places| OthersChange::Cells(places.into())));
                    self.others.add(cells, &mut theirs.shared);
                }
                OthersChange::Object { key, fields, cells } => {
                    for_edit_before.push(self.go_past_object(key, fields.as_ref(), cells));
                }
                OthersChange::TabsOrSettings => return Err(ChangeRefusal::NotMadeHere),
            }
        }

        // An edit that moves nothing leaves them, and what is shared of them, as they are.
        if moves_cells {
            *theirs = for_edit_before.into();
        }
        Ok(())
    }

    /// Returns the object for the edit that was made before this one.
    fn go_past_object(
        &mut self,
        key: &ObjectKey,
        fields: Option<&ChangedFields>,
        cells: &[SheetArea],
    ) -> OthersChange {
        self.undo.leave_out(key, fields);
        self.others_objects.retain(|(own, _)| own != key);
        let on_cells: OthersCells = cells.iter().cloned().collect();
        let before = OthersChange::Object {
            key: key.clone(),
            fields: fields.cloned(),
            cells: self.after_undo(on_cells.clone(), objects_after).areas(),
        };
        if !on_cells.is_empty() {
            self.others_objects.push((key.clone(), on_cells));
        }
        before
    }

    /// Returns the lines for the edit that was made before this one.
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
        let mut passing = Passing::new(vec![theirs.clone()]);
        let mut left = Vec::with_capacity(self.undo.parts().len());
        for own in self.undo.parts() {
            left.extend(part_after(own, &mut passing, formulas)?);
        }

        let must_be_whole = self.moves().any(|own| moves_cells_out_of_lines(&own.moved));
        let earlier = if must_be_whole && passing.is_shortened {
            left.clear();
            let moved = self.moves().flat_map(|own| own.moved.moved_areas());
            self.torn = places_after_all(self.torn.areas().into_iter().chain(moved), sheet, edit);
            let mut done = self.what_stays();
            done.extend(OthersChange::of(&theirs));
            done
        } else {
            self.torn.follow_lines(sheet, &[edit]);
            passing.earlier.iter().flat_map(OthersChange::of).collect()
        };

        self.undo = Undo::new(left);
        for (_, cells) in &mut self.others_objects {
            cells.follow_lines(sheet, &[edit]);
        }
        Ok(earlier)
    }

    /// Where places of the workbook as it is now are once this edit is undone.
    fn after_undo(
        &self,
        places: OthersCells,
        after_move: fn(&MoveChange, Vec<SheetArea>) -> OthersCells,
    ) -> OthersCells {
        self.moves()
            .fold(places, |so_far, own| after_move(&own.moved, so_far.areas()))
    }

    fn left(&self) -> Result<LeftOfStep, BlockError> {
        if !self.torn.is_empty() {
            return Ok(LeftOfStep::Torn(self.torn.areas()));
        }

        let on_objects = self.others_objects.iter();
        let mut theirs = Theirs {
            cells: self.others.all(),
            objects: on_objects.flat_map(|(_, cells)| cells.areas()).collect(),
        };
        let mut left = Vec::with_capacity(self.undo.parts().len());
        let mut left_out = Vec::new();
        for own in self.undo.parts() {
            if let Some(held) = own.part.moved().and_then(|moved| theirs.held_by(moved)) {
                return Ok(LeftOfStep::HeldBy(held));
            }
            let part = theirs.left_of(&own.part, &mut left_out)?;
            if !part.is_empty() {
                left.push(UndoPart {
                    part,
                    already_closed: own.already_closed.clone(),
                });
            }
        }

        Ok(LeftOfStep::Parts {
            parts: left,
            others: left_out,
        })
    }
}

/// What others wrote, where it is when the next part of an undo is made.
struct Theirs {
    cells: MarkedCells,
    objects: Vec<SheetArea>,
}

impl Theirs {
    /// Goes past the move of the part.
    fn left_of(
        &mut self,
        part: &EditPart,
        left_out: &mut Vec<SheetArea>,
    ) -> Result<EditPart, BlockError> {
        let own = match part {
            EditPart::InPlace(changes) => {
                return Ok(EditPart::InPlace(self.without(changes, left_out)?));
            }
            EditPart::Move(own) => own,
        };

        let before = self.without(&own.before, left_out)?;
        self.cells = self.cells.after(&own.moved);
        let objects = std::mem::take(&mut self.objects);
        self.objects = objects_after(&own.moved, objects).areas();
        Ok(EditPart::Move(MovePart {
            before,
            moved: own.moved.clone(),
            after: self.without(&own.after, left_out)?,
        }))
    }

    /// The changes without the cells of others.
    fn without(
        &self,
        changes: &[InPlaceChange],
        left_out: &mut Vec<SheetArea>,
    ) -> Result<Vec<InPlaceChange>, BlockError> {
        let mut left = Vec::with_capacity(changes.len());
        for change in changes {
            let InPlaceChange::Cells(cells) = change else {
                left.push(change.clone());
                continue;
            };
            let areas = cells.written_areas().into_iter();
            let written: Vec<_> = areas.map(|area| on_sheet(cells.sheet_id(), area)).collect();
            let theirs: Vec<Area> = written
                .iter()
                .flat_map(|own| self.cells.among(own))
                .collect();
            if theirs.is_empty() {
                left.push(change.clone());
                continue;
            }

            let rest = cells.without(&theirs)?;
            left.extend(rest.changes.into_iter().map(InPlaceChange::from));
            // Nobody wrote a formula that only follows a move.
            if !matches!(cells, CellChange::FollowedFormulas { .. }) {
                let skipped = theirs.into_iter();
                left_out.extend(skipped.map(|area| on_sheet(cells.sheet_id(), area)));
            }
        }
        Ok(left)
    }

    /// Somebody else's cell or whole object isn't removed, and what they wrote into cut or
    /// pushed cells isn't moved. A sort takes their cells along with the rows that they
    /// wrote to.
    fn held_by(&self, moved: &MoveChange) -> Option<SheetArea> {
        let wiped = cells_wiped_by(moved);
        if let Some(cells) = &wiped {
            let mut objects = self.objects.iter();
            if let Some(object) = objects.find(|object| cells.has_all_of(object)) {
                return Some(object.clone());
            }
        }

        let moved_cells = match moved {
            MoveChange::Permute(_) => Vec::new(),
            // Empty for whole lines.
            MoveChange::Shift { .. } | MoveChange::CutToSheet { .. } => moved.moved_areas(),
        };
        let wiped_cells = wiped.map(|own| own.cells);
        wiped_cells
            .into_iter()
            .chain(moved_cells)
            .find_map(|cells| {
                let area = self.cells.among(&cells).next()?;
                Some(on_sheet(&cells.sheet_id, area))
            })
    }
}

/// What is in these cells before a move is gone after it.
struct WipedCells {
    cells: SheetArea,
    /// A cut takes along what is in its source, also where that overlaps its target.
    taken_along: Option<Area>,
}

impl WipedCells {
    fn has_all_of(&self, object: &SheetArea) -> bool {
        object.sheet_id == self.cells.sheet_id
            && self.cells.area.covers(object.area)
            && self
                .taken_along
                .is_none_or(|source| !source.covers(object.area))
    }
}

/// Each kind of move has to say here what it removes or pastes over.
fn cells_wiped_by(moved: &MoveChange) -> Option<WipedCells> {
    let (sheet, area, taken_along) = match moved {
        MoveChange::Shift { sheet, shift } => match shift {
            Shift::Lines(LineShift::Remove(lines)) => (sheet, cells_of_lines(*lines)?, None),
            Shift::Part(part) => match part.shift() {
                LineShift::Remove(lines) => {
                    let across = cells_of_lines(part.across())?;
                    (sheet, cells_of_lines(lines)?.intersection(across)?, None)
                }
                LineShift::Insert(_) | LineShift::Move(_) => return None,
            },
            Shift::Cut(cut) => (sheet, cut.target(), Some(cut.source())),
            Shift::Lines(LineShift::Insert(_) | LineShift::Move(_)) => return None,
        },
        MoveChange::CutToSheet { target, cut, .. } => (target, cut.target(), None),
        MoveChange::Permute(_) => return None,
    };

    Some(WipedCells {
        cells: on_sheet(sheet, area),
        taken_along,
    })
}

/// What is left of the part once `passing` was made before it. More than one when somebody has
/// parted the lines that it moves.
fn part_after(
    own: &UndoPart,
    passing: &mut Passing,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<UndoPart>, BlockError> {
    let mut already_closed = own.already_closed.clone();
    for (sheet, edit) in passing.earlier.iter().filter_map(lines_of) {
        already_closed.follow_lines(sheet, edit);
    }

    let moving = match &own.part {
        EditPart::InPlace(changes) => {
            let part = EditPart::InPlace(in_place_after(changes, passing, formulas)?);
            let left = (!part.is_empty()).then_some(UndoPart {
                part,
                already_closed,
            });
            return Ok(left.into_iter().collect());
        }
        EditPart::Move(moving) => moving,
    };

    let before = in_place_after(&moving.before, passing, formulas)?;
    let moves = passing.pass(Change::Move(moving.moved.clone()), formulas)?;
    let mut parts: Vec<UndoPart> = Vec::with_capacity(moves.len());
    for change in moves {
        let Change::Move(moved) = change else {
            unreachable!("a move stays a move")
        };
        let next_closed = {
            let mut closed = already_closed.clone();
            if let MoveChange::Shift {
                sheet,
                shift: Shift::Lines(edit),
            } = &moved
            {
                closed.follow_lines(sheet, *edit);
            }
            closed
        };
        parts.push(UndoPart {
            part: EditPart::Move(MovePart {
                before: Vec::new(),
                moved,
                after: Vec::new(),
            }),
            already_closed: std::mem::replace(&mut already_closed, next_closed),
        });
    }
    if parts.is_empty() {
        return Ok(parts);
    }

    let after = in_place_after(&moving.after, passing, formulas)?;
    if let Some(EditPart::Move(first)) = parts.first_mut().map(|own| &mut own.part) {
        first.before = before;
    }
    if let Some(EditPart::Move(last)) = parts.last_mut().map(|own| &mut own.part) {
        last.after = after;
    }
    Ok(parts)
}

fn in_place_after(
    changes: &[InPlaceChange],
    passing: &mut Passing,
    formulas: &dyn FormulaReferences,
) -> Result<Vec<InPlaceChange>, BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        for part in passing.pass(change.clone().into(), formulas)? {
            match part {
                Change::Cells(cells) => left.push(cells.into()),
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

fn cells_of_object(key: &ObjectKey, object: Option<&DocumentObject>) -> Vec<SheetArea> {
    let mut cells = Vec::new();
    if let (ObjectScope::Sheet(sheet_id), Some(changed)) = (&key.scope, object) {
        for_each_area(changed, &mut |area| cells.push(on_sheet(sheet_id, area)));
    }
    cells
}

#[cfg(test)]
mod tests;
