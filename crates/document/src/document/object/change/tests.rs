use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::ObjectChanges;
use crate::document::ids::SheetId;
use crate::record::{from_json, to_json, RecordError};

const PUT: &str = r#"{"type":"note","sheetId":"s1","put":{"id":"n1","cell":"A1","text":"a"}}"#;
const REMOVE: &str = r#"{"type":"link","sheetId":"s1","remove":"l1"}"#;

fn error(changes: &str) -> Option<RecordError> {
    from_json::<ObjectChanges>(changes).err()
}

#[test]
fn changes_are_written_as_they_were_read() {
    let changes = format!("[{PUT},{REMOVE}]");
    let read: ObjectChanges = from_json(&changes).unwrap();
    assert_eq!(to_json(&read), changes);
    assert_eq!(to_json(&ObjectChanges::default()), "[]");
}

#[test]
fn saved_changes_follow_a_later_edit_of_their_sheet() {
    let changes: ObjectChanges = from_json(&format!("[{PUT},{REMOVE}]")).unwrap();
    let (edited, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let first_row = Lines::new(Axis::Row, 0, 1).unwrap();
    let inserted = Shift::Lines(LineShift::Insert(first_row));
    let removed = Shift::Lines(LineShift::Remove(first_row));

    let moved_note = PUT.replace("A1", "A2");
    let after_insert = changes.clone().after_shift(&edited, inserted);
    assert_eq!(to_json(&after_insert), format!("[{moved_note},{REMOVE}]"));

    assert_eq!(changes.clone().after_shift(&other, inserted), changes);

    let after_removal = changes.after_shift(&edited, removed);
    assert_eq!(to_json(&after_removal), format!("[{REMOVE}]"));
}

#[test]
fn a_change_does_one_thing_to_one_object() {
    assert_eq!(
        error(&format!("[{PUT},{PUT}]")),
        Some(RecordError::InvalidField(String::new()))
    );

    let without_sheet = r#"[{"type":"note","remove":"n1"}]"#;
    assert_eq!(
        error(without_sheet),
        Some(RecordError::InvalidField("[0].sheetId".to_owned()))
    );

    let both = PUT.replace("\"put\"", "\"remove\":\"n1\",\"put\"");
    assert_eq!(
        error(&format!("[{both}]")),
        Some(RecordError::InvalidField("[0]".to_owned()))
    );
    assert_eq!(
        error(r#"[{"type":"note","sheetId":"s1"}]"#),
        Some(RecordError::MissingField("[0].put".to_owned()))
    );
    assert_eq!(
        error(r#"[{"type":"unknown","remove":"n1"}]"#),
        Some(RecordError::InvalidField("[0].type".to_owned()))
    );
}
