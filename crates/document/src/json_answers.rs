use sheetwrite_base::Area;

use crate::document::{Document, DocumentRefusal, MovedObjects};
use crate::edits::problems::RefusedCells;
use crate::edits::refused_changes::RefusedChanges;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object_type::ObjectType;
use crate::record::OnDemandCode;
use crate::record::{
    from_json_with, to_json, write_string, Choice, ObjectWriter, Record, RecordError,
};
use crate::tabs::TabRefusal;

/// Why nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeError {
    Unreadable(RecordError),
    Refused(DocumentRefusal),
}

impl From<RecordError> for ChangeError {
    fn from(error: RecordError) -> Self {
        Self::Unreadable(error)
    }
}

impl From<DocumentRefusal> for ChangeError {
    fn from(refusal: DocumentRefusal) -> Self {
        Self::Refused(refusal)
    }
}

impl Document {
    /// [`Self::change_tabs_and_objects`] with changes of objects as JSON.
    pub fn change_from_json(&mut self, changes: &str) -> Result<ObjectChanges, ChangeError> {
        self.change_from_json_with(changes, OnDemandCode::Loaded)
    }

    /// [`Self::change_from_json`] in a browser, see [`from_json_with`].
    pub fn change_from_json_with(
        &mut self,
        changes: &str,
        code: OnDemandCode,
    ) -> Result<ObjectChanges, ChangeError> {
        let objects: ObjectChanges = from_json_with(changes, code)?;
        let (_, undo) = self.change_tabs_and_objects(Vec::new(), objects)?;
        Ok(undo)
    }
}

/// `{"changed":[{"type":"note","sheetId":"s1"}],"undo":[…]}`: the types of which
/// objects changed, by sheet, and the changes that undo it.
#[must_use]
pub fn change_answer(undo: &ObjectChanges) -> String {
    let mut out = "{".to_owned();
    write_changed_places(&mut out, undo, &[]);
    write_changes(&mut out, "undo", undo);
    out.push('}');
    out
}

/// As [`change_answer`], for objects that moved with their cells. `undo` is what
/// is left to do after moving the cells back, and `afterMovingBack` holds the same
/// objects as they are then.
#[must_use]
pub fn move_answer(moved: &MovedObjects) -> String {
    let mut out = "{".to_owned();
    let shifted = moved.shifted.as_ref().map_or(&[][..], |all| &all.lists);
    write_changed_places(&mut out, &moved.previous, shifted);
    write_changes(&mut out, "undo", &moved.not_restored_by_moving_back);
    write_changes(&mut out, "afterMovingBack", &moved.after_moving_back);
    out.push('}');
    out
}

fn write_changes(out: &mut String, name: &str, changes: &ObjectChanges) {
    out.push(',');
    write_string(out, name);
    out.push(':');
    changes.write(out);
}

/// A list with `"shifted":true` differs only in the places of its objects, which
/// [`shifted_areas`] gives.
fn write_changed_places(
    out: &mut String,
    changed: &ObjectChanges,
    shifted: &[(ObjectScope, ObjectType)],
) {
    let mut places: Vec<_> = changed
        .iter()
        .map(|(key, _)| (&key.scope, key.object_type, false))
        .collect();
    places.dedup();

    // Both lists are in the order of scopes and types. One that has other changes
    // too counts as changed.
    for (scope, object_type) in shifted {
        let place = places
            .partition_point(|&(other, other_type, _)| (other, other_type) < (scope, *object_type));
        let is_changed = places
            .get(place)
            .is_some_and(|&(other, other_type, _)| (other, other_type) == (scope, *object_type));
        if !is_changed {
            places.insert(place, (scope, *object_type, true));
        }
    }

    out.push_str("\"changed\":[");
    for (position, (scope, object_type, is_shifted)) in places.into_iter().enumerate() {
        if position > 0 {
            out.push(',');
        }

        let mut place = ObjectWriter::open(out);
        place.field("type", &object_type);
        if let ObjectScope::Sheet(sheet_id) = scope {
            place.field("sheetId", sheet_id);
        }
        place.field("shifted", &is_shifted);
        place.close();
    }
    out.push(']');
}

/// The first and last row and column of each object of a list, in its order: four
/// numbers each. `None` when an object is on several areas or points to cells.
#[must_use]
pub fn shifted_areas(
    document: &Document,
    sheet_id: &SheetId,
    object_type: &str,
) -> Option<Vec<u32>> {
    let known_type = ObjectType::from_word(object_type)?;
    let scope = ObjectScope::Sheet(sheet_id.clone());

    let mut numbers = Vec::new();
    for object in document.objects().iter(&scope, known_type) {
        numbers.extend(corners_of(object.only_place()?));
    }

    Some(numbers)
}

const fn corners_of(area: Area) -> [u32; 4] {
    let (first, last) = (area.first(), area.last());

    [
        first.row.index(),
        first.col.index(),
        last.row.index(),
        last.col.index(),
    ]
}

/// Every object, as the changes that put them into an empty document.
#[must_use]
pub fn document_as_changes(document: &Document) -> String {
    let mut changes = ObjectChanges::default();
    for (scope, object) in document.objects().all() {
        changes.push(ObjectKey::of(object, scope), Some(object.clone()));
    }

    to_json(&changes)
}

/// The objects of one type on a sheet, or in the workbook without one, as a list.
/// `None` for a type that doesn't exist.
#[must_use]
pub fn objects_answer(
    document: &Document,
    sheet_id: Option<&SheetId>,
    object_type: &str,
) -> Option<String> {
    let known_type = ObjectType::from_word(object_type)?;
    let scope = sheet_id.map_or(ObjectScope::Workbook, |id| ObjectScope::Sheet(id.clone()));

    let mut out = "[".to_owned();
    for (position, object) in document.objects().iter(&scope, known_type).enumerate() {
        if position > 0 {
            out.push(',');
        }
        object.write(&mut out);
    }

    out.push(']');
    Some(out)
}

/// `{"refused":{"code":"overlaps-merge","type":"merge","sheetId":"s1","id":"m1"}}`
/// or `{"refused":{"code":"invalid-field","field":"[0].put.text"}}`.
#[must_use]
pub fn refusal_answer(error: &ChangeError) -> String {
    let mut out = "{\"refused\":".to_owned();
    let mut refused = ObjectWriter::open(&mut out);
    match error {
        ChangeError::Unreadable(unreadable) => {
            refused.string("code", unreadable.code());
            if let Some(field) = unreadable.field() {
                refused.string("field", field);
            }
        }
        ChangeError::Refused(DocumentRefusal::Tab(refusal)) => {
            refused.string("code", refusal.code());
            if let Some(sheet_id) = refusal.sheet_id() {
                refused.field("sheetId", sheet_id);
            }
        }
        ChangeError::Refused(DocumentRefusal::NoSuchSheet(sheet_id)) => {
            refused.string("code", TabRefusal::NOT_FOUND);
            refused.field("sheetId", sheet_id);
        }
        ChangeError::Refused(DocumentRefusal::Object(refusal)) => {
            refused.string("code", refusal.code());
            if let Some(key) = refusal.object() {
                refused.field("type", &key.object_type);
                if let ObjectScope::Sheet(sheet_id) = &key.scope {
                    refused.field("sheetId", sheet_id);
                }
                refused.field("id", &key.id);
            }
        }
    }

    refused.close();
    out.push('}');
    out
}

/// `{"changesLocks":1,"refused":[{"operation":0,"code":"locked","rangeId":"r1",
/// "message":"…","areas":[2,0,2,3]}]}`: what [`crate::refused_changes`] found, with the
/// first row and column and the last row and column of each area. `None` when nothing
/// is refused and no operation changes a lock for another.
#[must_use]
pub fn refused_changes_answer(found: &RefusedChanges) -> Option<String> {
    if found.refused.is_empty() && found.changes_locks.is_none() {
        return None;
    }

    let mut out = "{".to_owned();
    if let Some(operation) = &found.changes_locks {
        out.push_str("\"changesLocks\":");
        operation.write(&mut out);
        out.push(',');
    }

    out.push_str("\"refused\":[");
    for (position, (operation, cells)) in found.refused.iter().enumerate() {
        let RefusedCells { problem, areas } = cells;
        if position > 0 {
            out.push(',');
        }

        let mut entry = ObjectWriter::open(&mut out);
        entry.field_always("operation", operation);
        entry.field("code", &problem.code);
        if let Some(range) = &problem.object {
            entry.field("rangeId", &range.id);
        }
        entry.string("message", &problem.message);
        let corners: Vec<u32> = areas.iter().copied().flat_map(corners_of).collect();
        entry.list("areas", &corners);
        entry.close();
    }

    out.push_str("]}");
    Some(out)
}

#[cfg(test)]
mod tests;
