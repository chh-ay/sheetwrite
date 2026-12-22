use super::ObjectChanges;
use crate::record::{from_json, to_json, RecordError};

const PUT: &str = r#"{"type":"note","sheetId":"s1","put":{"id":"n1","cell":{"rowIndex":0,"columnIndex":0},"text":"a"}}"#;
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
        error(r#"[{"type":"picture","remove":"n1"}]"#),
        Some(RecordError::InvalidField("[0].type".to_owned()))
    );
}
