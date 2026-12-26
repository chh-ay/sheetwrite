//! What locks say about taking back an edit of notes, rules, settings and tabs.

use sheetwrite_base::Area;

use super::undo::NotUndone;
use super::{AllowedChange, EditedObject};
use crate::change::{Change, ChangeRefusal};
use crate::document::without_cells::{without_cells, WithoutCells};
use crate::document::DocumentChanges;
use crate::edits::apply::Permissions;
use crate::edits::problems::locked_sheets_problem;
use crate::edits::workbook::{EditedSheet, UndoableWorkbook};
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;
use crate::problem::Problem;
use crate::sheet_settings::SettingsChange;
use crate::tabs::TabChange;

/// One part of an undo, which asks the same locks as the edit did.
enum UndonePart {
    Object(UndoneObject),
    Settings {
        sheet: EditedSheet,
        change: SettingsChange,
    },
    Tab {
        sheet: EditedSheet,
        change: TabChange,
    },
    /// Its sheet isn't there, so only the workbook can say no.
    ReturningSheet,
}

impl UndonePart {
    fn problems(&self, workbook: &impl UndoableWorkbook, given: &Permissions) -> Vec<Problem> {
        let allowed = match self {
            Self::Object(object) => return object.problems(workbook, given),
            Self::Settings { sheet, change } => {
                AllowedChange::settings(sheet, change.clone(), workbook, given)
            }
            Self::Tab { sheet, change } => {
                AllowedChange::tabs(sheet, vec![change.clone()], workbook, given)
            }
            Self::ReturningSheet => {
                let locked = workbook.locks_sheets().then(locked_sheets_problem);
                return locked.into_iter().collect();
            }
        };
        allowed.err().unwrap_or_default()
    }
}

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
                undone.extend(undone_parts(own, workbook)?);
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
    undone: &[UndonePart],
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
        held: Option<DocumentObject>,
        undone: Option<SharedObject>,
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
fn undone_parts(
    changes: &DocumentChanges,
    workbook: &impl UndoableWorkbook,
) -> Result<Vec<UndonePart>, ChangeRefusal> {
    let DocumentChanges {
        // Whoever may open the workbook can protect it and take that back.
        workbook: _,
        tabs,
        settings,
        objects,
        patches,
    } = changes;

    let returns = |sheet_id: &SheetId| {
        let adds_it = |change: &TabChange| matches!(change, TabChange::Add { tab, .. } if tab.sheet_id == *sheet_id);
        tabs.iter().any(adds_it)
    };
    let sheet = |sheet_id: &SheetId| {
        let found = workbook.sheet_with_id(sheet_id);
        found.ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
    };

    let mut undone = Vec::new();
    for change in tabs {
        undone.push(if returns(change.sheet_id()) {
            UndonePart::ReturningSheet
        } else {
            UndonePart::Tab {
                sheet: sheet(change.sheet_id())?,
                change: change.clone(),
            }
        });
    }
    // What comes back with its sheet was judged when the sheet was.
    for (sheet_id, change) in settings.iter().filter(|(own, _)| !returns(own)) {
        undone.push(UndonePart::Settings {
            sheet: sheet(sheet_id)?,
            change: change.clone(),
        });
    }

    let comes_back =
        |key: &ObjectKey| matches!(&key.scope, ObjectScope::Sheet(own) if returns(own));
    let asked = |key: &ObjectKey| asks_locks(key) && !comes_back(key);
    for (key, object) in objects.iter().filter(|(key, _)| asked(key)) {
        let after = object.cloned().map(SharedObject::from);
        let one = UndoneObject::new(key, workbook.object(key), after, workbook)?;
        undone.extend(one.map(UndonePart::Object));
    }
    for patch in patches {
        let key = patch.key();
        let before = workbook.object(&key).filter(|_| asks_locks(&key));
        let after = before.as_ref().and_then(|own| patch.applied_to(own));
        let one = UndoneObject::new(&key, before, after.map(Into::into), workbook)?;
        undone.extend(one.map(UndonePart::Object));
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
