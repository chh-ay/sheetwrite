//! A step that a person can undo or redo, and what others did since.

use sheetwrite_base::{Area, LineShift, Shift};

use crate::block_area::cells_of_lines;
use crate::cell_block::builder::BlockError;
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::passed_edits::PassedEdit;
use crate::change::{on_sheet, Change, Undo};
use crate::document::DocumentChanges;
use crate::formula::FormulaReferences;
use crate::ids::SheetId;
use crate::object::change::ObjectKey;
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
}

/// Somebody else's change as a step sees it: where it is, without its content.
#[derive(Clone, Debug)]
pub enum OthersChange {
    Lines { sheet: SheetId, edit: LineShift },
    Cells(SheetArea),
    Object(ObjectKey),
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
        if let Change::Document(changes) = change {
            let DocumentChanges {
                tabs,
                settings,
                objects,
            } = changes;
            debug_assert!(
                tabs.is_empty() && settings.is_empty(),
                "the engine makes neither yet, so no step knows what to do about them"
            );

            let keys = objects.iter().map(|(key, _)| key.clone());
            return keys.map(Self::Object).collect();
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
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u32 {
        self.revision
    }

    /// A later edit belongs to the step. It's taken back first.
    pub fn join(&mut self, later: Undo) {
        let mut changes = later.into_changes();
        changes.extend_from_slice(self.undo.changes());
        self.undo = Undo::new(changes);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.undo.changes().is_empty()
    }

    #[must_use]
    pub fn byte_length(&self) -> usize {
        self.undo.byte_length()
    }

    /// Fits the step to the workbook after `theirs`. Returns `theirs` as they are for the
    /// step that was made before this one.
    ///
    /// # Errors
    ///
    /// When there is no room for the cells that are left. The step fits nothing any more
    /// then, nor do those before it.
    pub fn go_past(
        &mut self,
        theirs: Vec<OthersChange>,
        formulas: &dyn FormulaReferences,
    ) -> Result<Vec<OthersChange>, BlockError> {
        let mut for_step_before = Vec::with_capacity(theirs.len());
        for change in theirs {
            match change {
                OthersChange::Lines { sheet, edit } => {
                    for_step_before.extend(self.go_past_lines(&sheet, edit, formulas)?);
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
            }
        }

        Ok(for_step_before)
    }

    /// For the steps before this one, when it can't be made: what its edit did stays, as if
    /// somebody else had done it.
    #[must_use]
    pub fn what_stays(&self) -> Vec<OthersChange> {
        let edit = self.undo.changes().iter().rev();
        let parts = edit.flat_map(OthersChange::of).map(|part| match part {
            OthersChange::Lines { sheet, edit } => OthersChange::Lines {
                sheet,
                edit: edit.reversed(),
            },
            OthersChange::Cells(_) | OthersChange::Object(_) => part,
        });
        parts.collect()
    }

    pub(crate) fn left(&self) -> Result<LeftOfStep, BlockError> {
        let sheets = self.others.sheets();
        let mut others: Vec<SheetArea> = sheets
            .flat_map(|sheet| {
                self.others
                    .on_sheet(sheet)
                    .map(|area| on_sheet(sheet, area))
            })
            .collect();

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
    ) -> Result<impl Iterator<Item = OthersChange>, BlockError> {
        let theirs = Change::Shift {
            sheet: sheet.clone(),
            shift: Shift::Lines(edit),
        };
        let passed = PassedEdit::new(self.undo.changes(), vec![theirs], formulas)?;
        self.undo = Undo::new(passed.left);
        self.others.follow_lines(sheet, &[edit]);

        let earlier = passed.earlier.into_iter();
        Ok(earlier.flat_map(|change| OthersChange::of(&change)))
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

        let parts = edit.split(place.area).into_iter();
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
