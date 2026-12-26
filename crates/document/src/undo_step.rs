//! A step that a person can undo or redo, and what others did since.

use sheetwrite_base::{Area, LineShift, Shift};

use crate::block_area::cells_of_lines;
use crate::cell_block::builder::BlockError;
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::passed_edits::{moves_cells_out_of_lines, PassedEdit};
use crate::change::{on_sheet, Change, Undo};
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::object::change::ObjectKey;
use crate::record::FieldSet;
use crate::sheet_area::SheetArea;
use crate::undo_steps::others_cells::OthersCells;

/// Nobody can take back what somebody else wrote, so a step knows those cells.
#[derive(Debug, Default)]
pub struct UndoStep {
    undo: Undo,
    /// The local revision that the edit made. It stays while the step is undone and redone.
    revision: u32,
    /// Where they are now.
    others: OthersCells,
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
    Object(ObjectKey),
    Fields(FieldsOfObject),
    /// No step knows yet what to do about them.
    TabsOrSettings,
}

#[derive(Clone, Debug)]
pub struct FieldsOfObject {
    key: ObjectKey,
    fields: FieldSet,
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
        if let Change::Shift {
            sheet,
            shift: Shift::Lines(edit),
        } = change
        {
            return vec![Self::Lines {
                sheet: sheet.clone(),
                edit: *edit,
            }];
        }
        if let Change::Document(changes) | Change::FollowedObjects(changes) = change {
            let DocumentChanges {
                workbook,
                tabs,
                settings,
                objects,
                patches,
            } = changes;
            let keys = objects.iter().map(|(key, _)| key.clone());
            let mut parts: Vec<_> = keys.map(Self::Object).collect();
            parts.extend(patches.iter().map(|patch| {
                Self::Fields(FieldsOfObject {
                    key: patch.key(),
                    fields: patch.fields(),
                })
            }));
            if !workbook.is_empty() || !tabs.is_empty() || !settings.is_empty() {
                parts.push(Self::TabsOrSettings);
            }
            return parts;
        }

        if matches!(change, Change::FollowedFormulas { .. }) {
            return Vec::new();
        }

        let areas = change.touched_areas().into_iter();
        areas.map(Self::Cells).collect()
    }
}

impl UndoStep {
    #[must_use]
    pub fn new(undo: Undo, revision: u32) -> Self {
        Self {
            undo,
            revision,
            others: OthersCells::default(),
            torn: OthersCells::default(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u32 {
        self.revision
    }

    /// A later edit belongs to the step. It's taken back first.
    pub fn join(&mut self, later: Self) {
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
                OthersChange::Object(key) => {
                    self.undo.leave_out(&key);
                    for_step_before.push(OthersChange::Object(key));
                }
                OthersChange::Fields(changed) => {
                    self.undo.leave_out_fields(&changed.key, changed.fields);
                    for_step_before.push(OthersChange::Fields(changed));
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
            OthersChange::Cells(_)
            | OthersChange::Object(_)
            | OthersChange::Fields(_)
            | OthersChange::TabsOrSettings => part,
        });
        parts.collect()
    }

    pub(crate) fn left(&self) -> Result<LeftOfStep, BlockError> {
        if !self.torn.is_empty() {
            return Ok(LeftOfStep::Torn(self.torn.areas()));
        }

        let mut others = self.others.areas();

        let mut left = Vec::with_capacity(self.undo.changes().len());
        let mut left_out: Vec<SheetArea> = Vec::new();
        for change in self.undo.changes() {
            if let Some(held) = held_by_others(change, &others) {
                return Ok(LeftOfStep::HeldBy(held));
            }
            if change.moves_cells() {
                let moved = others.into_iter();
                others = moved.flat_map(|cells| place_after(change, cells)).collect();
            }

            let shared = shared_cells(&change.touched_areas(), &others);
            if change.moves_cells() || shared.is_empty() {
                left.push(change.clone());
                continue;
            }
            let areas: Vec<Area> = shared.iter().map(|cells| cells.area).collect();
            if let AfterEarlier::Left { changes, .. } = change.without(&areas)? {
                left.extend(changes);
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
        let theirs = Change::Shift {
            sheet: sheet.clone(),
            shift: Shift::Lines(edit),
        };
        let mine = self.undo.changes();
        let passed = PassedEdit::new(mine, vec![theirs.clone()], formulas)?;

        let earlier = if passed.left.is_empty() && mine.iter().any(moves_cells_out_of_lines) {
            let moved = mine.iter().flat_map(Change::moved_areas);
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
        self.others.follow_lines(sheet, &[edit]);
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

/// A line with somebody else's cell isn't removed, and what they wrote into cut or sorted
/// cells isn't moved.
fn held_by_others(change: &Change, others: &[SheetArea]) -> Option<SheetArea> {
    let removed = if let Change::Shift {
        sheet,
        shift: Shift::Lines(LineShift::Remove(lines)),
    } = change
    {
        cells_of_lines(*lines).map(|area| on_sheet(sheet, area))
    } else {
        None
    };

    let mut taken = change.moved_areas();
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

fn place_after(change: &Change, place: SheetArea) -> Vec<SheetArea> {
    if let Change::Shift {
        sheet,
        shift: Shift::Lines(edit),
    } = change
    {
        if *sheet != place.sheet_id {
            return vec![place];
        }

        let parts = edit.split(place.area);
        return parts.map(|(_, area)| on_sheet(sheet, area)).collect();
    }

    // The cell can be anywhere in what a cut or a sort moves. Rather leave out too much than
    // write over what somebody else wrote.
    let moved = change.moved_areas();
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
