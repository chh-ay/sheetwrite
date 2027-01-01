use crate::document::{Document, DocumentChanges, DocumentRefusal, MovedObjects};
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::MadeBy;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::OnDemandCode;
use crate::record::{
    from_json_with, to_json, write_list, write_list_with, write_string, Choice, ObjectWriter,
    Record, RecordError,
};
use crate::sheet_settings::SettingsChange;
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
    /// [`Self::change`] with changes of objects and settings as JSON. Tabs are refused:
    /// a sheet comes and goes with its cells, which only an edit takes along.
    pub fn change_from_json(&mut self, changes: &str) -> Result<DocumentChanges, ChangeError> {
        self.change_from_json_with(changes, OnDemandCode::Loaded, MadeBy::ThisPerson)
    }

    /// [`Self::change_from_json`] where code can be missing, see [`from_json_with`].
    pub fn change_from_json_with(
        &mut self,
        changes: &str,
        code: OnDemandCode,
        made_by: MadeBy,
    ) -> Result<DocumentChanges, ChangeError> {
        let read: DocumentChanges = from_json_with(changes, code)?;
        if !read.tabs.is_empty() {
            return Err(RecordError::InvalidField("type".to_owned()).into());
        }
        Ok(self.change_made_by(read, made_by)?)
    }
}

/// `{"changed":[{"type":"note","sheetId":"s1"}],"undo":[…]}`: the types of which
/// objects changed, by sheet, and the changes that undo it. Settings of a sheet have
/// the type `settings`.
#[must_use]
pub fn change_answer(undo: &DocumentChanges) -> String {
    let mut out = "{".to_owned();
    let sheets = undo.settings.iter().map(|(sheet_id, _)| sheet_id);
    write_changed_places(&mut out, &undo.objects, &[], sheets.collect());
    write_changes(&mut out, "undo", undo);
    out.push('}');
    out
}

/// As [`change_answer`], for objects and settings that moved with their cells. `undo` is
/// what is left to do after moving the cells back, and `afterMovingBack` holds the same
/// objects as they are then. `sheets` are those whose settings moved.
#[must_use]
pub fn move_answer(
    moved: &MovedObjects,
    sheets: &[SheetId],
    lost_settings: Vec<(SheetId, SettingsChange)>,
) -> String {
    let mut out = "{".to_owned();
    let shifted = moved.shifted.as_ref().map_or(&[][..], |all| &all.lists);
    write_changed_places(&mut out, &moved.previous, shifted, sheets.iter().collect());

    let undo = DocumentChanges {
        settings: lost_settings,
        ..moved.not_restored_by_moving_back.clone().into()
    };
    write_changes(&mut out, "undo", &undo);
    write_changes(&mut out, "afterMovingBack", &moved.after_moving_back);
    if !moved.problems.is_empty() {
        out.push_str(",\"problems\":");
        write_list(&mut out, &moved.problems);
    }
    out.push('}');
    out
}

fn write_changes(out: &mut String, name: &str, changes: &impl Record) {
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
    mut sheets_with_settings: Vec<&SheetId>,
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

    sheets_with_settings.sort_unstable();
    sheets_with_settings.dedup();

    out.push_str("\"changed\":");
    let of_objects = places.into_iter().map(|(scope, object_type, is_shifted)| {
        let sheet_id = match scope {
            ObjectScope::Sheet(id) => Some(id),
            ObjectScope::Workbook => None,
        };
        (object_type.word(), sheet_id, is_shifted)
    });
    let of_settings = sheets_with_settings
        .into_iter()
        .map(|id| ("settings", Some(id), false));
    write_list_with(
        out,
        of_objects.chain(of_settings),
        |(name, sheet_id, is_shifted), list| {
            let mut place = ObjectWriter::open(list);
            place.field("type", &name.to_owned());
            if let Some(id) = sheet_id {
                place.field("sheetId", id);
            }
            place.field("shifted", &is_shifted);
            place.close();
        },
    );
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
        let area = object.only_place()?;
        let (first, last) = (area.first(), area.last());
        numbers.extend([
            first.row.index(),
            first.col.index(),
            last.row.index(),
            last.col.index(),
        ]);
    }

    Some(numbers)
}

/// Lists of problems, such as one for each sheet of a file.
#[must_use]
pub fn problems_answer<'a>(lists: impl IntoIterator<Item = &'a [Problem]>) -> String {
    let mut out = "[".to_owned();
    for (position, problems) in lists.into_iter().enumerate() {
        if position > 0 {
            out.push(',');
        }
        write_list(&mut out, problems);
    }

    out.push(']');
    out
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
        ChangeError::Refused(DocumentRefusal::SheetWithoutCells(sheet_id)) => {
            refused.field("code", &ProblemCode::SheetWithoutCells);
            refused.field("sheetId", sheet_id);
        }
        ChangeError::Refused(DocumentRefusal::Object(refusal)) => {
            refused.field("code", &refusal.code());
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
