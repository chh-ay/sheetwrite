//! A step that a person can undo or redo, and what others did since.

use sheetwrite_base::{Area, LineShift, Shift};

use crate::cell_block::builder::BlockError;
use crate::change::after_earlier_lines::AfterEarlier;
use crate::change::passed_edits::PassedEdit;
use crate::change::{Change, Undo};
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

/// A step without the cells that others wrote since.
#[derive(Debug)]
pub(crate) struct LeftOfStep {
    pub changes: Vec<Change>,
    pub left_out: Vec<LeftOutOnSheet>,
}

#[derive(Debug)]
pub(crate) struct LeftOutOnSheet {
    pub sheet_id: SheetId,
    /// Each of them once.
    pub areas: Vec<Area>,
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
            let keys = changes.objects.iter().map(|(key, _)| key.clone());
            return keys.map(Self::Object).collect();
        }

        let areas = change.touched_areas().into_iter();
        areas.map(Self::Cells).collect()
    }
}

impl LeftOfStep {
    fn leave_out(&mut self, sheet_id: &SheetId, areas: Vec<Area>) {
        let mut on_sheets = self.left_out.iter_mut();
        if let Some(same) = on_sheets.find(|same| same.sheet_id == *sheet_id) {
            let new: Vec<Area> = areas
                .into_iter()
                .filter(|area| !same.areas.contains(area))
                .collect();
            same.areas.extend(new);
        } else {
            self.left_out.push(LeftOutOnSheet {
                sheet_id: sheet_id.clone(),
                areas,
            });
        }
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

    pub(crate) fn left(&self) -> Result<LeftOfStep, BlockError> {
        let mut left = LeftOfStep {
            changes: Vec::with_capacity(self.undo.changes().len()),
            left_out: Vec::new(),
        };
        for change in self.undo.changes() {
            let Some(written) = change.written_cells() else {
                left.changes.push(change.clone());
                continue;
            };
            let others: Vec<Area> = self.others.on_sheet(written.sheet_id).collect();
            let shared: Vec<Area> = written
                .areas
                .iter()
                .flat_map(|area| others.iter().filter_map(|other| area.intersection(*other)))
                .collect();
            if shared.is_empty() {
                left.changes.push(change.clone());
                continue;
            }

            if let AfterEarlier::Left { changes, .. } = change.without(&shared)? {
                left.changes.extend(changes);
            }
            left.leave_out(written.sheet_id, shared);
        }

        Ok(left)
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
        let after = parts.map(|(_, area)| SheetArea {
            sheet_id: sheet.clone(),
            area,
        });
        return after.collect();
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
