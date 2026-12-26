//! A step that a person can undo or redo, and what others did since.

pub(crate) mod already_closed;
mod marks;

use std::rc::Rc;

use sheetwrite_base::{Area, LineShift, Shift};

use self::marks::{places_after, MarkedCells, Marks, SharedMarks};
use crate::block_area::cells_of_lines;
use crate::cell_block::builder::BlockError;
use crate::change::edit_part::{EditPart, InPlaceChange, MovePart, Undo, UndoPart};
use crate::change::passed_edits::{lines_of, moves_cells_out_of_lines, Passing};
use crate::change::{on_sheet, CellChange, Change, MoveChange};
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::DocumentObject;
use crate::objects::for_each_area;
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

/// Why a step and those before it can't be fitted to what others did. They would write to the
/// wrong places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotFitted {
    Memory,
    TabsOrSettings,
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

impl From<BlockError> for NotFitted {
    fn from(_: BlockError) -> Self {
        Self::Memory
    }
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
        } = changes;
        let own = objects.iter().map(|(key, object)| Self::Object {
            key: key.clone(),
            cells: cells_of_object(key, object),
        });
        let mut parts: Vec<_> = own.collect();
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
    /// Why it can't be fitted.
    pub fn go_past(
        &mut self,
        theirs: &mut PassingChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<(), NotFitted> {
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
        let done = changes.flat_map(|change| OthersChange::of(&change));
        let done = done.map(|part| match part {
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
    ) -> Result<(), NotFitted> {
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
                    if moves_cells {
                        let before = self.places_after_undo(OthersCells::clone(cells));
                        for_edit_before.push(OthersChange::Cells(Rc::new(before)));
                    }
                    self.others.add(cells, &mut theirs.shared);
                }
                OthersChange::Object { key, cells } => {
                    self.undo.leave_out(key);
                    let on_cells: OthersCells = cells.iter().cloned().collect();
                    for_edit_before.push(OthersChange::Object {
                        key: key.clone(),
                        cells: self.places_after_undo(on_cells.clone()).areas(),
                    });
                    self.others_objects.retain(|(own, _)| own != key);
                    if !on_cells.is_empty() {
                        self.others_objects.push((key.clone(), on_cells));
                    }
                }
                OthersChange::TabsOrSettings => return Err(NotFitted::TabsOrSettings),
            }
        }

        // An edit that moves nothing leaves them, and what is shared of them, as they are.
        if moves_cells {
            *theirs = for_edit_before.into();
        }
        Ok(())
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

    /// Where cells of the workbook as it is now are once this edit is undone.
    fn places_after_undo(&self, cells: OthersCells) -> OthersCells {
        self.moves().fold(cells, |places, own| {
            places_after(&own.moved, places.areas())
        })
    }

    fn left(&self) -> Result<LeftOfStep, BlockError> {
        if !self.torn.is_empty() {
            return Ok(LeftOfStep::Torn(self.torn.areas()));
        }

        let mut others = self.others.all();
        let on_objects = self.others_objects.iter();
        let mut objects: Vec<_> = on_objects.flat_map(|(_, cells)| cells.areas()).collect();

        let mut left = Vec::with_capacity(self.undo.parts().len());
        let mut left_out = Vec::new();
        for own in self.undo.parts() {
            let part = match &own.part {
                EditPart::InPlace(changes) => {
                    EditPart::InPlace(without(changes, &others, &mut left_out)?)
                }
                EditPart::Move(MovePart {
                    before,
                    moved,
                    after,
                }) => {
                    if let Some(held) = held_by_others(moved, &others, &objects) {
                        return Ok(LeftOfStep::HeldBy(held));
                    }
                    let before = without(before, &others, &mut left_out)?;
                    others = others.after(moved);
                    objects = places_after(moved, objects).areas();
                    EditPart::Move(MovePart {
                        before,
                        moved: moved.clone(),
                        after: without(after, &others, &mut left_out)?,
                    })
                }
            };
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

    let MovePart {
        before,
        moved,
        after,
    } = match &own.part {
        EditPart::InPlace(changes) => {
            let part = EditPart::InPlace(in_place_after(changes, passing, formulas)?);
            let left = (!part.is_empty()).then_some(UndoPart {
                part,
                already_closed,
            });
            return Ok(left.into_iter().collect());
        }
        EditPart::Move(own) => own,
    };

    let before = in_place_after(before, passing, formulas)?;
    let moves = passing.pass(Change::Move(moved.clone()), formulas)?;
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

    let after = in_place_after(after, passing, formulas)?;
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

/// The changes without the cells of others.
fn without(
    changes: &[InPlaceChange],
    others: &MarkedCells,
    left_out: &mut Vec<SheetArea>,
) -> Result<Vec<InPlaceChange>, BlockError> {
    let mut left = Vec::with_capacity(changes.len());
    for change in changes {
        let InPlaceChange::Cells(cells) = change else {
            left.push(change.clone());
            continue;
        };
        let written = cells.written_areas().into_iter();
        let written = written.map(|area| on_sheet(cells.sheet_id(), area));
        let written: Vec<_> = written.collect();
        let shared: Vec<Area> = written.iter().flat_map(|own| others.among(own)).collect();
        if shared.is_empty() {
            left.push(change.clone());
            continue;
        }

        let rest = cells.without(&shared)?;
        left.extend(rest.changes.into_iter().map(InPlaceChange::from));
        // Nobody wrote a formula that only follows a move.
        if !matches!(cells, CellChange::FollowedFormulas { .. }) {
            let shared = shared.into_iter();
            left_out.extend(shared.map(|area| on_sheet(cells.sheet_id(), area)));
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
    if let (ObjectScope::Sheet(sheet_id), Some(object)) = (&key.scope, object) {
        for_each_area(object, &mut |area| cells.push(on_sheet(sheet_id, area)));
    }
    cells
}

/// Lines with somebody else's cell or whole object aren't removed, and what they wrote into cut
/// or pushed cells isn't moved. A sort takes their cells along with the rows that they wrote to.
fn held_by_others(
    moved: &MoveChange,
    others: &MarkedCells,
    objects: &[SheetArea],
) -> Option<SheetArea> {
    let taken = match moved {
        MoveChange::Shift {
            sheet,
            shift: Shift::Lines(LineShift::Remove(lines)),
        } => {
            let removed = on_sheet(sheet, cells_of_lines(*lines)?);
            let mut on_it = objects.iter().filter(|own| own.sheet_id == *sheet);
            if let Some(object) = on_it.find(|own| removed.area.covers(own.area)) {
                return Some(object.clone());
            }
            vec![removed]
        }
        MoveChange::Shift {
            shift: Shift::Lines(LineShift::Insert(_) | LineShift::Move(_)),
            ..
        }
        | MoveChange::Permute(_) => Vec::new(),
        MoveChange::Shift {
            shift: Shift::Part(_) | Shift::Cut(_),
            ..
        }
        | MoveChange::CutToSheet { .. } => moved.moved_areas(),
    };
    taken.iter().find_map(|cells| {
        let area = others.among(cells).next()?;
        Some(on_sheet(&cells.sheet_id, area))
    })
}

#[cfg(test)]
mod tests;
