//! What locks say about taking back an edit of notes, rules and the like.

use sheetwrite_base::Area;

use super::undo::NotUndone;
use super::{AllowedChange, EditedObject};
use crate::change::{Change, ChangeRefusal};
use crate::document::without_cells::{without_cells, WithoutCells};
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::workbook::{EditedSheet, UndoableWorkbook};
use crate::ids::ObjectScope;
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;
use crate::problem::Problem;

/// What an undo makes of one object: the reverse of the edit, on the workbook as it is now.
struct UndoneObject {
    sheet: Option<EditedSheet>,
    edited: EditedObject,
    /// Set if it only gives these cells back to the object, or takes them again.
    only_cells: Option<Vec<Area>>,
}

impl AllowedChange {
    /// `Err` if an object is closed to the caller, before the undo and once it is made. No
    /// part of the step is made then.
    pub(in crate::edits) fn judge_undone_objects(
        changes: &[Change],
        workbook: &mut impl UndoableWorkbook,
        given: &Permissions,
    ) -> Result<(), NotUndone> {
        let mut undone = Vec::new();
        for change in changes {
            if let Change::Document(own) = change {
                undone.extend(undone_objects(own, workbook)?);
            }
        }

        let before = problems_of_each(&undone, workbook, given);
        if before.iter().all(Vec::is_empty) {
            return Ok(());
        }

        let after = workbook.on_trial(changes, |tried| problems_of_each(&undone, tried, given))?;
        let both_times = before.into_iter().zip(after);
        let closed: Vec<_> = both_times
            .filter(|(_, later)| !later.is_empty())
            .flat_map(|(problems, _)| problems)
            .collect();
        if closed.is_empty() {
            Ok(())
        } else {
            Err(NotUndone::Closed(closed))
        }
    }
}

fn problems_of_each(
    undone: &[UndoneObject],
    workbook: &impl UndoableWorkbook,
    given: &Permissions,
) -> Vec<Vec<Problem>> {
    let problems = undone.iter().map(|one| one.problems(workbook, given));
    problems.collect()
}

impl UndoneObject {
    /// `None` if nothing changes.
    fn new(
        key: &ObjectKey,
        before: Option<DocumentObject>,
        after: Option<SharedObject>,
        workbook: &impl UndoableWorkbook,
    ) -> Result<Option<Self>, ChangeRefusal> {
        let sheet = match &key.scope {
            ObjectScope::Workbook => None,
            ObjectScope::Sheet(id) => {
                let sheet = workbook.sheet_with_id(id);
                Some(sheet.ok_or_else(|| ChangeRefusal::NoSuchSheet(id.clone()))?)
            }
        };

        let mut only_cells = None;
        let edited = match (before, after) {
            (None, None) => return Ok(None),
            (None, Some(after)) => EditedObject::New((*after).clone()),
            (Some(before), None) => EditedObject::Removed(before),
            (Some(before), Some(after)) => {
                only_cells = given_or_taken(key, &before, &after, workbook);
                let patch = ObjectPatch::between(key.scope.clone(), &before, after);
                let Some(patch) = patch.filter(|patch| !patch.is_empty()) else {
                    return Ok(None);
                };
                EditedObject::Changed { before, patch }
            }
        };

        Ok(Some(Self {
            sheet,
            edited,
            only_cells,
        }))
    }

    /// What the sheet has to allow is asked for the whole step.
    fn problems(&self, workbook: &impl UndoableWorkbook, given: &Permissions) -> Vec<Problem> {
        let cells = self.only_cells.clone();
        let areas = cells.unwrap_or_else(|| self.edited.areas());
        self.edited
            .closed(self.sheet.as_ref(), areas, workbook, given)
    }
}

/// Every field is named, so that a new one doesn't compile until somebody decides about it.
fn undone_objects(
    changes: &DocumentChanges,
    workbook: &impl UndoableWorkbook,
) -> Result<Vec<UndoneObject>, ChangeRefusal> {
    let DocumentChanges {
        workbook: workbook_settings,
        tabs,
        settings,
        objects,
        patches,
    } = changes;
    if !workbook_settings.is_empty() || !tabs.is_empty() || !settings.is_empty() {
        return Err(ChangeRefusal::NotMadeHere);
    }

    let mut undone = Vec::new();
    for (key, after) in objects.iter().filter(|(key, _)| asks_locks(key)) {
        let after = after.cloned().map(SharedObject::from);
        let one = UndoneObject::new(key, workbook.object(key), after, workbook)?;
        undone.extend(one);
    }
    for patch in patches {
        let key = patch.key();
        let before = workbook.object(&key).filter(|_| asks_locks(&key));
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

/// The mark of a spill says what the sheet shows already, and a table remembers the keys of a
/// sort, whose move asks.
const fn asks_locks(key: &ObjectKey) -> bool {
    !matches!(key.object_type, ObjectType::SpillHolder | ObjectType::Table)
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
