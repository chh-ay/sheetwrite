use crate::document::{Document, MovedObjects};
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::ObjectType;
use crate::record::{from_json, to_json, write_string, ObjectWriter, Record, RecordError};

/// Why nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeError {
    Unreadable(RecordError),
    Refused(ObjectRefusal),
}

impl From<RecordError> for ChangeError {
    fn from(error: RecordError) -> Self {
        Self::Unreadable(error)
    }
}

impl From<ObjectRefusal> for ChangeError {
    fn from(refusal: ObjectRefusal) -> Self {
        Self::Refused(refusal)
    }
}

impl Document {
    /// [`Self::change`] with changes as JSON.
    pub fn change_from_json(&mut self, changes: &str) -> Result<ObjectChanges, ChangeError> {
        Ok(self.change(from_json(changes)?)?)
    }
}

/// `{"changed":[{"type":"note","sheetId":"s1"}],"undo":[…]}`: the types of which
/// objects changed, by sheet, and the changes that undo it.
#[must_use]
pub fn change_answer(undo: &ObjectChanges) -> String {
    let mut out = "{".to_owned();
    write_changed_places(&mut out, undo);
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
    write_changed_places(&mut out, &moved.previous);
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

fn write_changed_places(out: &mut String, changed: &ObjectChanges) {
    // The keys are in the order of their scopes and types.
    let mut places: Vec<_> = changed
        .iter()
        .map(|(key, _)| (&key.scope, key.object_type))
        .collect();
    places.dedup();

    out.push_str("\"changed\":[");
    for (position, (scope, object_type)) in places.into_iter().enumerate() {
        if position > 0 {
            out.push(',');
        }

        let mut place = ObjectWriter::open(out);
        place.field("type", &object_type);
        if let ObjectScope::Sheet(sheet_id) = scope {
            place.field("sheetId", sheet_id);
        }
        place.close();
    }
    out.push(']');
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
        ChangeError::Refused(refusal) => {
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

#[cfg(test)]
mod tests;
