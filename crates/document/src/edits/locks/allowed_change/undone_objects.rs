//! What locks say about taking back an edit of notes, rules and other objects.

use sheetwrite_base::Area;

use super::{locks_of, EditedObject, LocksOfObject};
use crate::change::ChangeRefusal;
use crate::document::without_cells::{without_cells, WithoutCells};
use crate::document::DocumentChanges;
use crate::edits::locks::closed_cells::Asked;
use crate::edits::problems::RefusedCells;
use crate::edits::workbook::{EditedSheet, UndoableWorkbook};
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;

/// What an undo makes of one object: the reverse of the edit, on the workbook as it is now.
pub(super) struct UndoneObject {
    pub(super) key: ObjectKey,
    sheet: Option<EditedSheet>,
    edited: EditedObject,
    locks: LocksOfObject,
    /// Set if it only gives these cells back to the object, or takes them again.
    only_cells: Option<Vec<Area>>,
}

impl UndoneObject {
    /// `None` if nothing changes.
    fn new(
        key: &ObjectKey,
        held: Option<DocumentObject>,
        undone: Option<SharedObject>,
        workbook: &impl UndoableWorkbook,
    ) -> Result<Option<Self>, ChangeRefusal> {
        let locks = locks_of(key.object_type).ok_or(ChangeRefusal::NotMadeHere)?;
        let sheet = match &key.scope {
            ObjectScope::Workbook => None,
            ObjectScope::Sheet(id) => {
                let sheet = workbook.sheet_with_id(id);
                Some(sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(id.clone()))?)
            }
        };

        let mut only_cells = None;
        let edited = match (held, undone) {
            (None, None) => return Ok(None),
            (None, Some(after)) => EditedObject::New((*after).clone()),
            (Some(before), None) => EditedObject::Removed(before),
            (Some(before), Some(after)) => {
                only_cells = given_or_taken(key, &before, &after, workbook);
                match ObjectPatch::between(key.scope.clone(), &before, after) {
                    Some(patch) if !patch.is_empty() => EditedObject::Changed { before, patch },
                    _ => return Ok(None),
                }
            }
        };

        Ok(Some(Self {
            key: key.clone(),
            sheet,
            edited,
            locks,
            only_cells,
        }))
    }

    pub(super) fn refused(
        &self,
        workbook: &impl UndoableWorkbook,
        asked: &Asked<'_>,
    ) -> Vec<RefusedCells> {
        let cells = self.only_cells.clone();
        let areas = cells.unwrap_or_else(|| self.edited.areas());
        self.edited
            .refused(self.locks, self.sheet.as_ref(), areas, workbook, asked)
    }
}

/// Every field is named, so that a new one doesn't compile until somebody decides about it.
pub(super) fn undone_objects(
    changes: &DocumentChanges,
    comes_or_goes: &dyn Fn(&SheetId) -> bool,
    workbook: &impl UndoableWorkbook,
) -> Result<Vec<UndoneObject>, ChangeRefusal> {
    let DocumentChanges {
        // `closed_settings` asks about these.
        workbook: _,
        tabs: _,
        settings: _,
        objects,
        patches,
    } = changes;
    let is_judged = |key: &ObjectKey| {
        // The marks of spills say what the sheet shows already.
        key.object_type == ObjectType::SpillHolder
            || matches!(&key.scope, ObjectScope::Sheet(own) if comes_or_goes(own))
    };

    let mut undone = Vec::new();
    for (key, object) in objects.iter().filter(|(key, _)| !is_judged(key)) {
        let after = object.cloned().map(SharedObject::from);
        undone.extend(UndoneObject::new(
            key,
            workbook.object(key),
            after,
            workbook,
        )?);
    }
    for patch in patches.iter().filter(|patch| !is_judged(&patch.key())) {
        let key = patch.key();
        let before = workbook.object(&key);
        let after = before.as_ref().and_then(|own| patch.applied_to(own));
        undone.extend(UndoneObject::new(
            &key,
            before,
            after.map(Into::into),
            workbook,
        )?);
    }

    Ok(undone)
}

/// The cells that one of the two has more, if nothing else is different.
fn given_or_taken(
    key: &ObjectKey,
    before: &DocumentObject,
    after: &DocumentObject,
    workbook: &impl UndoableWorkbook,
) -> Option<Vec<Area>> {
    let (areas_before, areas_after) = (areas_of(before), areas_of(after));
    let given = more_in(&areas_after, &areas_before);
    let taken = more_in(&areas_before, &areas_after);
    let (larger, smaller, cells) = match (given.is_empty(), taken.is_empty()) {
        (false, true) => (after, before, given),
        (true, false) => (before, after, taken),
        _ => return None,
    };

    let left = without_cells(larger, &cells, key, workbook.formula_references()).ok()?;
    matches!(left, WithoutCells::Smaller(rest) if rest == *smaller).then_some(cells)
}

fn areas_of(object: &DocumentObject) -> Vec<Area> {
    let mut areas = Vec::new();
    for_each_area(object, &mut |area| areas.push(area));
    areas
}

fn more_in(areas: &[Area], others: &[Area]) -> Vec<Area> {
    let more = areas.iter().flat_map(|area| area.without_all(others));
    more.collect()
}
