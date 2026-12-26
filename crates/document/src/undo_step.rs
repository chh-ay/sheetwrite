//! A step that a person can undo or redo, and what others did since.

pub(crate) mod already_closed;

use sheetwrite_base::{Area, LineShift, Shift};

use already_closed::AlreadyClosed;

use crate::block_area::cells_of_lines;
use crate::cell_block::builder::BlockError;
use crate::change::passed_edits::{moves_cells_out_of_lines, PassedEdit};
use crate::change::{on_sheet, CellChange, Change, MoveChange, Undo};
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
    undo: Undo,
    /// The local revision that the edit made. It stays while the step is undone and redone.
    revision: u32,
    /// What stopped it right after its edit. Only what has closed since stops it.
    already_closed: AlreadyClosed,
    /// Where they are now.
    others: OthersCells,
    /// Such as a note that somebody else has put into a row of the edit.
    others_objects: Vec<(ObjectKey, OthersCells)>,
    /// Cells that the edit moved out of their lines, once somebody else has changed lines
    /// among them. They stay where they are, so nothing is left of the step but the reason.
    torn: OthersCells,
}

/// Somebody else's change as a step sees it: where it is, without its content.
#[derive(Clone, Debug)]
pub enum OthersChange {
    Lines {
        sheet: SheetId,
        edit: LineShift,
    },
    Cells(SheetArea),
    /// Without cells when it's gone, or on none.
    Object {
        key: ObjectKey,
        cells: Vec<SheetArea>,
    },
    /// No step knows yet what to do about them.
    TabsOrSettings,
}

/// What a step can still do beside other people.
#[derive(Debug)]
pub(crate) enum LeftOfStep {
    Changes {
        changes: Vec<Change>,
        /// Left out, because others wrote there since. Each area once, sheet by sheet.
        others: Vec<SheetArea>,
    },
    /// The step would remove or move these cells, which somebody else wrote.
    HeldBy(SheetArea),
    /// Somebody else changed lines among these cells, which the step would move.
    Torn(Vec<SheetArea>),
}

impl OthersChange {
    /// A cut or a sort counts as written cells: a step aims at rows and columns, not at
    /// what is in them.
    #[must_use]
    pub fn of(change: &Change) -> Vec<Self> {
        if let Change::Move(MoveChange::Shift {
            sheet,
            shift: Shift::Lines(edit),
        }) = change
        {
            return vec![Self::Lines {
                sheet: sheet.clone(),
                edit: *edit,
            }];
        }
        if let Change::Document(changes) = change {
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
            return parts;
        }

        if matches!(change, Change::Cells(CellChange::FollowedFormulas { .. })) {
            return Vec::new();
        }

        let areas = change.touched_areas().into_iter();
        areas.map(Self::Cells).collect()
    }
}

impl UndoStep {
    #[must_use]
    pub fn new(undo: Undo, revision: u32, already_closed: AlreadyClosed) -> Self {
        Self {
            undo,
            revision,
            already_closed,
            others: OthersCells::default(),
            others_objects: Vec::new(),
            torn: OthersCells::default(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u32 {
        self.revision
    }

    /// A later edit belongs to the step. It's taken back first.
    pub fn join(&mut self, later: Self) {
        for change in later.what_stays() {
            if let OthersChange::Lines { sheet, edit } = change {
                self.already_closed.follow_lines(&sheet, edit);
            }
        }
        self.already_closed.join(&later.already_closed);

        let mut changes = later.undo.into_changes();
        changes.extend_from_slice(self.undo.changes());
        self.undo = Undo::new(changes);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.undo.changes().is_empty() && self.torn.is_empty()
    }

    #[must_use]
    pub const fn byte_length(&self) -> usize {
        self.undo.byte_length()
    }

    /// Fits the step to the workbook after `theirs`. Returns `theirs` as they are for the
    /// step that was made before this one, or `None` when the step can't be fitted. It would
    /// write to the wrong places then, and so would those before it.
    #[must_use]
    pub fn go_past(
        &mut self,
        theirs: Vec<OthersChange>,
        formulas: &dyn FormulaReferences,
    ) -> Option<Vec<OthersChange>> {
        let mut for_step_before = Vec::with_capacity(theirs.len());
        for change in theirs {
            match change {
                OthersChange::Lines { sheet, edit } => {
                    for_step_before.extend(self.go_past_lines(&sheet, edit, formulas).ok()?);
                }
                OthersChange::Cells(area) => {
                    let before = self.places_after_undo(area.clone());
                    for_step_before.extend(before.into_iter().map(OthersChange::Cells));
                    self.others.add(area.sheet_id, area.area);
                }
                OthersChange::Object { key, cells } => {
                    self.undo.leave_out(&key);
                    let places = cells.iter().cloned();
                    let before = places.flat_map(|area| self.places_after_undo(area));
                    let before = before.collect();
                    self.others_objects.retain(|(own, _)| *own != key);
                    if !cells.is_empty() {
                        let mut on_cells = OthersCells::default();
                        for SheetArea { sheet_id, area } in cells {
                            on_cells.add(sheet_id, area);
                        }
                        self.others_objects.push((key.clone(), on_cells));
                    }
                    for_step_before.push(OthersChange::Object { key, cells: before });
                }
                OthersChange::TabsOrSettings => return None,
            }
        }

        Some(for_step_before)
    }

    /// What its edit did, for steps that have to go past it: as if somebody else had done it.
    #[must_use]
    pub fn what_stays(&self) -> Vec<OthersChange> {
        let edit = self.undo.changes().iter().rev();
        let parts = edit.flat_map(OthersChange::of).map(|part| match part {
            OthersChange::Lines { sheet, edit } => OthersChange::Lines {
                sheet,
                edit: edit.reversed(),
            },
            OthersChange::Cells(_) | OthersChange::Object { .. } | OthersChange::TabsOrSettings => {
                part
            }
        });
        parts.collect()
    }

    pub(crate) const fn already_closed(&self) -> &AlreadyClosed {
        &self.already_closed
    }

    pub(crate) fn left(&self) -> Result<LeftOfStep, BlockError> {
        if !self.torn.is_empty() {
            return Ok(LeftOfStep::Torn(self.torn.areas()));
        }

        let mut others = self.others.areas();
        let on_objects = self.others_objects.iter();
        let mut objects: Vec<_> = on_objects.flat_map(|(_, cells)| cells.areas()).collect();

        let mut left = Vec::with_capacity(self.undo.changes().len());
        let mut left_out: Vec<SheetArea> = Vec::new();
        for change in self.undo.changes() {
            if let Some(held) = held_by_others(change, &others, &objects) {
                return Ok(LeftOfStep::HeldBy(held));
            }
            if change.moves_cells() {
                let moved = others.into_iter();
                others = moved.flat_map(|cells| place_after(change, cells)).collect();
                let moved = objects.into_iter();
                objects = moved.flat_map(|cells| place_after(change, cells)).collect();
            }

            let shared = shared_cells(&change.touched_areas(), &others);
            if change.moves_cells() || shared.is_empty() {
                left.push(change.clone());
                continue;
            }
            let areas: Vec<Area> = shared.iter().map(|cells| cells.area).collect();
            if let Change::Cells(cells) = change {
                let rest = cells.without(&areas)?;
                left.extend(rest.changes.into_iter().map(Change::from));
            }
            left_out.extend(shared);
        }

        left_out.sort_by(|one, next| one.sheet_id.cmp(&next.sheet_id));
        left_out.dedup();
        Ok(LeftOfStep::Changes {
            changes: left,
            others: left_out,
        })
    }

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
        let mine = self.undo.changes();
        let passed = PassedEdit::new(mine, vec![theirs.clone()], formulas)?;

        let earlier = if passed.left.is_empty() && mine.iter().any(moves_cells_out_of_lines) {
            let moved = mine.iter().flat_map(moved_areas);
            for cells in moved.collect::<Vec<_>>() {
                self.torn.add(cells.sheet_id, cells.area);
            }
            let mut done = self.what_stays();
            done.extend(OthersChange::of(&theirs));
            done
        } else {
            passed.earlier.iter().flat_map(OthersChange::of).collect()
        };

        self.undo = Undo::new(passed.left);
        self.already_closed.follow_lines(sheet, edit);
        self.others.follow_lines(sheet, &[edit]);
        for (_, cells) in &mut self.others_objects {
            cells.follow_lines(sheet, &[edit]);
        }
        self.torn.follow_lines(sheet, &[edit]);
        Ok(earlier)
    }

    /// Where cells of the workbook as it is now are once this step is undone.
    fn places_after_undo(&self, area: SheetArea) -> Vec<SheetArea> {
        let mut places = vec![area];
        for change in self.undo.changes() {
            places = places
                .into_iter()
                .flat_map(|place| place_after(change, place))
                .collect();
        }
        places
    }
}

fn cells_of_object(key: &ObjectKey, object: Option<&DocumentObject>) -> Vec<SheetArea> {
    let mut cells = Vec::new();
    if let (ObjectScope::Sheet(sheet_id), Some(object)) = (&key.scope, object) {
        for_each_area(object, &mut |area| cells.push(on_sheet(sheet_id, area)));
    }
    cells
}

/// A line with somebody else's cell isn't removed, nor lines with a whole object of theirs,
/// and what they wrote into cut or sorted cells isn't moved.
fn held_by_others(
    change: &Change,
    others: &[SheetArea],
    objects: &[SheetArea],
) -> Option<SheetArea> {
    let removed = if let Change::Move(MoveChange::Shift {
        sheet,
        shift: Shift::Lines(LineShift::Remove(lines)),
    }) = change
    {
        cells_of_lines(*lines).map(|area| on_sheet(sheet, area))
    } else {
        None
    };

    if let Some(lines) = &removed {
        let mut on_it = objects.iter().filter(|own| own.sheet_id == lines.sheet_id);
        if let Some(object) = on_it.find(|own| lines.area.covers(own.area)) {
            return Some(object.clone());
        }
    }

    let mut taken = moved_areas(change);
    taken.extend(removed);
    shared_cells(&taken, others).into_iter().next()
}

fn shared_cells(cells: &[SheetArea], others: &[SheetArea]) -> Vec<SheetArea> {
    let pairs = cells.iter().flat_map(|own| {
        let same_sheet = others.iter().filter(|other| other.sheet_id == own.sheet_id);
        same_sheet.filter_map(|other| {
            let area = own.area.intersection(other.area)?;
            Some(on_sheet(&own.sheet_id, area))
        })
    });
    pairs.collect()
}

/// Nothing for a change that leaves cells in their places.
fn moved_areas(change: &Change) -> Vec<SheetArea> {
    if let Change::Move(moved) = change {
        moved.moved_areas()
    } else {
        Vec::new()
    }
}

fn place_after(change: &Change, place: SheetArea) -> Vec<SheetArea> {
    if let Change::Move(MoveChange::Shift {
        sheet,
        shift: Shift::Lines(edit),
    }) = change
    {
        if *sheet != place.sheet_id {
            return vec![place];
        }

        let parts = edit.split(place.area);
        return parts.map(|(_, area)| on_sheet(sheet, area)).collect();
    }

    // The cell can be anywhere in what a cut or a sort moves. Rather leave out too much than
    // write over what somebody else wrote.
    let moved = moved_areas(change);
    let is_in_it = moved
        .iter()
        .any(|area| area.sheet_id == place.sheet_id && area.area.intersects(place.area));
    let mut places = vec![place];
    if is_in_it {
        places.extend(moved);
    }

    places
}

#[cfg(test)]
mod tests;
