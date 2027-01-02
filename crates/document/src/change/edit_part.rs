//! An edit in parts, as it is made and as it is taken back.

use std::collections::BTreeSet;

use sheetwrite_base::Shift;

use super::{CellChange, Change, MoveChange};
use crate::cell_block::builder::BlockError;
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::formula::{Formula, FormulaPlace};
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::record::ChangedFields;
use crate::sheet_settings::SettingsChange;
use crate::tabs::TabChange;
use crate::workbook_settings::WorkbookChange;

/// What takes a part back is a part again.
#[derive(Clone, Debug)]
pub enum EditPart {
    /// They ask the locks together, before the first of them is made.
    InPlace(Vec<InPlaceChange>),
    Move(MovePart),
}

/// A move with what belongs to it. Only the move asks the locks. If it can't be made, nothing
/// of it is.
#[derive(Clone, Debug)]
pub struct MovePart {
    /// For what takes a move back: what the move had brought back.
    pub before: Vec<InPlaceChange>,
    pub moved: MoveChange,
    /// For what takes a move back: what the move had taken away.
    pub after: Vec<InPlaceChange>,
}

/// All cells stay in their places.
#[derive(Clone, Debug)]
pub enum InPlaceChange {
    Cells(CellChange),
    Objects(DocumentChanges),
    /// They only changed because a move took them along. For formulas in cells, this is
    /// [`CellChange::FollowedFormulas`].
    FollowedObjects(DocumentChanges),
}

impl From<CellChange> for InPlaceChange {
    fn from(cells: CellChange) -> Self {
        Self::Cells(cells)
    }
}

impl From<DocumentChanges> for InPlaceChange {
    fn from(changes: DocumentChanges) -> Self {
        Self::Objects(changes)
    }
}

impl From<InPlaceChange> for Change {
    fn from(change: InPlaceChange) -> Self {
        match change {
            InPlaceChange::Cells(cells) => Self::Cells(cells),
            InPlaceChange::Objects(changes) | InPlaceChange::FollowedObjects(changes) => {
                Self::Document(changes)
            }
        }
    }
}

impl InPlaceChange {
    pub(crate) const fn as_cells(&self) -> Option<&CellChange> {
        match self {
            Self::Cells(cells) => Some(cells),
            Self::Objects(_) | Self::FollowedObjects(_) => None,
        }
    }

    /// Nobody wrote these formulas: they only followed a move.
    pub(crate) const fn is_repair(&self) -> bool {
        matches!(self, Self::Cells(CellChange::FollowedFormulas { .. }))
    }

    #[must_use]
    pub const fn as_objects(&self) -> Option<&DocumentChanges> {
        match self {
            Self::Cells(_) => None,
            Self::Objects(changes) | Self::FollowedObjects(changes) => Some(changes),
        }
    }

    /// Why its sheets can't take it. What a change may do with tabs and objects is asked
    /// when it's made.
    ///
    /// # Errors
    ///
    /// When it's for the cells of a dashboard.
    pub fn check_sheets(&self, document: &Document) -> Result<(), DocumentRefusal> {
        match self {
            Self::Cells(cells) => document.check_has_cells(cells.sheet_id()),
            Self::Objects(changes) | Self::FollowedObjects(changes) => {
                let settings = changes.settings.iter();
                let mut about_cells = settings.filter(|(_, change)| change.is_about_cells());
                about_cells.try_for_each(|(sheet_id, _)| document.check_has_cells(sheet_id))
            }
        }
    }

    pub(crate) const fn as_objects_mut(&mut self) -> Option<&mut DocumentChanges> {
        match self {
            Self::Cells(_) => None,
            Self::Objects(changes) | Self::FollowedObjects(changes) => Some(changes),
        }
    }
}

/// Where two of them are equal, one takes the cells of the other, which goes.
pub(crate) const fn is_joined_when_equal(key: &ObjectKey) -> bool {
    matches!(
        key.object_type,
        ObjectType::ConditionalFormat | ObjectType::ValidationRule
    )
}

/// The objects as they are afterwards, `None` for one that goes.
pub(crate) fn objects_after(
    changes: &DocumentChanges,
) -> impl Iterator<Item = (ObjectKey, Option<&DocumentObject>)> {
    let whole = changes.objects.iter().map(|(key, now)| (key.clone(), now));
    let patches = changes.patches.iter();
    whole.chain(patches.map(|patch| (patch.key(), Some(patch.whole()))))
}

/// Leaves out the objects of `is_out`. Returns whether one was there. A rule that goes does so
/// because others have taken its cells, so rules of its kind stay in together or not at all.
fn leave_out_objects(changes: &mut DocumentChanges, is_out: impl Fn(&ObjectKey) -> bool) -> bool {
    let out: BTreeSet<ObjectKey> = objects_after(changes)
        .map(|(key, _)| key)
        .filter(|key| is_out(key))
        .collect();
    let joined: Vec<ObjectKey> = changes
        .objects
        .iter()
        .filter(|(key, now)| now.is_none() && is_joined_when_equal(key))
        .map(|(key, _)| key.clone())
        .collect();
    let is_in_group = |key: &ObjectKey| {
        let is_like = |own: &&ObjectKey| own.is_in(&key.scope, key.object_type);
        joined.iter().any(|own| is_like(&own)) && out.iter().any(|own| is_like(&own))
    };
    let stays = |key: &ObjectKey| !out.contains(key) && !is_in_group(key);
    changes.objects.retain(|key, _| stays(key));
    changes.patches.retain(|patch| stays(&patch.key()));
    !out.is_empty()
}

impl MovePart {
    /// The objects that the move had changed.
    pub(crate) fn objects_behind(&mut self) -> Option<&mut DocumentChanges> {
        let mut lists = self.after.iter_mut().filter_map(|change| match change {
            InPlaceChange::FollowedObjects(changes) => Some(changes),
            InPlaceChange::Cells(_) | InPlaceChange::Objects(_) => None,
        });
        lists.next()
    }

    #[must_use]
    pub fn brings_content_back(&self) -> bool {
        let mut cells = self.after.iter().filter_map(InPlaceChange::as_cells);
        cells.any(|own| {
            own.parts().has_content() && !matches!(own, CellChange::FollowedFormulas { .. })
        })
    }
}

type RespellAny<'r> = dyn Fn(&str, FormulaPlace<'_>) -> String + 'r;

impl InPlaceChange {
    fn respell_formulas(&mut self, respell: &RespellAny<'_>) -> Result<(), BlockError> {
        let changes = match self {
            Self::Cells(cells) => {
                return cells.respell_formulas(&|sheet_id, cell, formula| {
                    let place = FormulaPlace {
                        sheet_id: Some(sheet_id),
                        cell: Some(cell),
                    };
                    let after = respell(formula, place);
                    (after != formula).then_some(after)
                });
            }
            Self::Objects(changes) | Self::FollowedObjects(changes) => changes,
        };

        for (key, object) in changes.objects.as_mut_slice() {
            let before = object.as_ref();
            if let Some(after) = before.and_then(|own| respelled(&key.scope, own, respell)) {
                *object = Some(after.into());
            }
        }
        for patch in &mut changes.patches {
            if let Some(after) = respelled(patch.scope(), patch.whole(), respell) {
                *patch = patch.moved_to(after);
            }
        }
        Ok(())
    }
}

/// `None` when it stays as it is. The formulas of a table are in its own cells.
fn respelled(
    scope: &ObjectScope,
    object: &DocumentObject,
    respell: &RespellAny<'_>,
) -> Option<DocumentObject> {
    let place = FormulaPlace {
        sheet_id: match scope {
            ObjectScope::Sheet(sheet_id) => Some(sheet_id),
            ObjectScope::Workbook => None,
        },
        cell: if let DocumentObject::Table(table) = object {
            Some(table.area.first())
        } else {
            None
        },
    };
    let after = object.with_spellings(&mut |formula| {
        Formula::new(&respell(formula.as_str(), place)).unwrap_or_else(|| formula.clone())
    })?;
    (after != *object).then_some(after)
}

impl EditPart {
    pub(crate) fn respell_formulas(&mut self, respell: &RespellAny<'_>) -> Result<(), BlockError> {
        let (first, then): (&mut [InPlaceChange], &mut [InPlaceChange]) = match self {
            Self::InPlace(changes) => (changes, &mut []),
            Self::Move(own) => (&mut own.before, &mut own.after),
        };
        let mut changes = first.iter_mut().chain(then);
        changes.try_for_each(|change| change.respell_formulas(respell))
    }

    /// The changes of one edit. What stands beside a move belongs to it.
    #[must_use]
    pub fn of_edit(changes: impl IntoIterator<Item = Change>) -> Vec<Self> {
        let mut parts = Vec::new();
        let mut before = Vec::new();
        for change in changes {
            let in_place = match change {
                Change::Cells(cells) => InPlaceChange::Cells(cells),
                Change::Document(changes) => InPlaceChange::Objects(changes),
                Change::Move(moved) => {
                    parts.push(Self::Move(MovePart {
                        before: std::mem::take(&mut before),
                        moved,
                        after: Vec::new(),
                    }));
                    continue;
                }
            };
            match parts.last_mut() {
                Some(Self::Move(own)) => own.after.push(in_place),
                Some(Self::InPlace(_)) | None => before.push(in_place),
            }
        }

        if !before.is_empty() {
            parts.push(Self::InPlace(before));
        }
        parts
    }

    /// One after the other, as they are made.
    pub fn into_changes(self) -> impl Iterator<Item = Change> {
        let (before, moved, after) = match self {
            Self::InPlace(changes) => (changes, None, Vec::new()),
            Self::Move(MovePart {
                before,
                moved,
                after,
            }) => (before, Some(moved), after),
        };
        let first = before.into_iter().map(Change::from);
        first
            .chain(moved.map(Change::Move))
            .chain(after.into_iter().map(Change::from))
    }

    /// Whether sheets come, go or change their tabs.
    #[must_use]
    pub fn changes_tabs(&self) -> bool {
        let mut documents = self.in_place().filter_map(InPlaceChange::as_objects);
        documents.any(|own| !own.tabs.is_empty())
    }

    #[must_use]
    pub const fn moves_cells(&self) -> bool {
        matches!(self, Self::Move(_))
    }

    pub(crate) const fn moved(&self) -> Option<&MoveChange> {
        match self {
            Self::InPlace(_) => None,
            Self::Move(own) => Some(&own.moved),
        }
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        match self {
            Self::InPlace(changes) => changes.is_empty(),
            Self::Move(_) => false,
        }
    }

    pub fn in_place(&self) -> impl DoubleEndedIterator<Item = &InPlaceChange> {
        let [before, after] = self.around_move();
        before.iter().chain(after)
    }

    /// What stands before its move and after it. All of it is before when there is none.
    pub(crate) const fn around_move(&self) -> [&[InPlaceChange]; 2] {
        match self {
            Self::InPlace(changes) => [changes.as_slice(), &[]],
            Self::Move(own) => [own.before.as_slice(), own.after.as_slice()],
        }
    }

    pub(crate) fn in_place_lists(&mut self) -> impl Iterator<Item = &mut Vec<InPlaceChange>> {
        let (first, second) = match self {
            Self::InPlace(changes) => (changes, None),
            Self::Move(own) => (&mut own.before, Some(&mut own.after)),
        };
        std::iter::once(first).chain(second)
    }

    /// A move takes formulas and objects along by itself. What it deletes is kept for the way
    /// back from the sheet, so nobody has to write it first.
    /// Rules that the edit had joined stay in, because this move joins none.
    pub(crate) fn leave_out_what_its_move_does(&mut self) {
        let Self::Move(own) = self else {
            return;
        };
        let deleted = own.moved.deleted_cells();
        let is_deleted = |cells: &CellChange| {
            deleted.as_ref().is_some_and(|gone| {
                let mut areas = cells.written_areas().into_iter();
                gone.sheet_id == *cells.sheet_id() && areas.all(|area| gone.area.covers(area))
            })
        };

        own.before.retain_mut(|change| match change {
            InPlaceChange::Cells(CellChange::FollowedFormulas { .. }) => false,
            InPlaceChange::Cells(cells) => !is_deleted(cells),
            InPlaceChange::Objects(_) => true,
            InPlaceChange::FollowedObjects(changes) => {
                let has_joined = {
                    let mut objects = changes.objects.iter();
                    objects.any(|(key, now)| now.is_none() && is_joined_when_equal(key))
                };
                changes.objects.retain(|key, _| is_joined_when_equal(key));
                has_joined
            }
        });
    }

    /// Of those, the ones that only followed a move.
    pub fn followed_objects(&self) -> impl Iterator<Item = (ObjectKey, Option<&DocumentObject>)> {
        let changes = self.in_place().filter_map(|change| match change {
            InPlaceChange::FollowedObjects(changes) => Some(changes),
            InPlaceChange::Cells(_) | InPlaceChange::Objects(_) => None,
        });
        changes.flat_map(objects_after)
    }

    /// The move takes these objects along from where they are by now.
    pub(crate) fn leave_out_followed(&mut self, is_out: impl Fn(&ObjectKey) -> bool) {
        let Self::Move(own) = self else {
            return;
        };
        if let Some(behind) = own.objects_behind() {
            leave_out_objects(behind, is_out);
        }
        own.after
            .retain(|change| change.as_objects().is_none_or(|own| !own.is_empty()));
    }

    pub fn changed_objects(&self) -> impl Iterator<Item = ObjectKey> + '_ {
        let changes = self.in_place().filter_map(InPlaceChange::as_objects);
        changes.flat_map(|own| {
            let whole = own.objects.iter().map(|(key, _)| key.clone());
            whole.chain(own.patches.iter().map(ObjectPatch::key))
        })
    }

    pub fn removed_sheets(&self) -> impl Iterator<Item = &SheetId> {
        let changes = self.in_place().filter_map(InPlaceChange::as_objects);
        let tabs = changes.flat_map(|own| &own.tabs);
        tabs.filter_map(|change| {
            if let TabChange::Remove { sheet_id } = change {
                Some(sheet_id)
            } else {
                None
            }
        })
    }

    /// Without those whose settings only move with their rows or columns.
    pub fn sheets_with_new_settings(&self) -> impl Iterator<Item = &SheetId> {
        let changes = self.in_place().filter_map(InPlaceChange::as_objects);
        changes.flat_map(|own| own.settings.iter().map(|(sheet_id, _)| sheet_id))
    }

    /// Somebody else has changed this object since, or only the `fields`. Returns whether the
    /// part changes them, too.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey, fields: Option<&ChangedFields>) -> bool {
        let mut is_in_it = false;
        for changes in self.in_place_lists() {
            changes.retain_mut(|change| match change {
                InPlaceChange::Cells(_) => true,
                InPlaceChange::Objects(changes) => {
                    is_in_it |= changes.leave_out(key, fields);
                    !changes.is_empty()
                }
                InPlaceChange::FollowedObjects(changes) => {
                    is_in_it |= match fields {
                        None => leave_out_objects(changes, |own| own == key),
                        Some(_) => changes.leave_out(key, fields),
                    };
                    !changes.is_empty()
                }
            });
        }
        is_in_it
    }

    /// Somebody else has changed these settings of the sheet since. Returns them as they were
    /// before this part, on the lines of then, and whether something of the part is left out.
    pub(crate) fn leave_out_settings(
        &mut self,
        sheet_id: &SheetId,
        theirs: SettingsChange,
    ) -> (Option<SettingsChange>, bool) {
        let lines = self.moved().and_then(|moved| match moved {
            MoveChange::Shift {
                sheet,
                shift: Shift::Lines(edit),
            } if sheet == sheet_id => Some(*edit),
            MoveChange::Shift { .. } | MoveChange::CutToSheet { .. } | MoveChange::Permute(_) => {
                None
            }
        });

        let mut then = Some(theirs);
        let mut has_left_out = false;
        for (place, changes) in self.in_place_lists().enumerate() {
            // The second list stands behind the move.
            if let Some(edit) = lines.filter(|_| place == 1) {
                then = then.and_then(|others| others.after_lines(edit).0);
            }
            let Some(others) = &then else {
                break;
            };
            for own in changes.iter_mut().filter_map(InPlaceChange::as_objects_mut) {
                has_left_out |= own.leave_out_settings(sheet_id, others);
            }
        }
        self.drop_empty_changes();
        (then, has_left_out)
    }

    /// Returns whether something of the part is left out.
    pub(crate) fn leave_out_of_workbook(&mut self, theirs: &WorkbookChange) -> bool {
        let mut has_left_out = false;
        for changes in self.in_place_lists() {
            for own in changes.iter_mut().filter_map(InPlaceChange::as_objects_mut) {
                has_left_out |= own.leave_out_of_workbook(theirs);
            }
        }
        self.drop_empty_changes();
        has_left_out
    }

    fn drop_empty_changes(&mut self) {
        for changes in self.in_place_lists() {
            changes.retain(|change| change.as_objects().is_none_or(|own| !own.is_empty()));
        }
    }

    /// Of the cells, the styles and the order of a sort. Everything else is small.
    pub(crate) fn byte_length(&self) -> usize {
        let held = self.in_place().map(|change| {
            let of_cells = match change {
                InPlaceChange::Cells(cells) => cells.byte_length(),
                InPlaceChange::Objects(_) | InPlaceChange::FollowedObjects(_) => 0,
            };
            size_of_val(change) + of_cells
        });
        let of_sort = match self {
            Self::Move(MovePart {
                moved: MoveChange::Permute(sort),
                ..
            }) => size_of_val(sort.order().as_slice()),
            Self::Move(_) | Self::InPlace(_) => 0,
        };
        size_of::<Self>() + held.sum::<usize>() + of_sort
    }
}
