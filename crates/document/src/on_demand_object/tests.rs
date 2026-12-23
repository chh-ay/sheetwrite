use crate::document::Document;
use crate::json_answers::ChangeError;
use crate::record::OnDemandCode;
use crate::record::{from_json, to_json, RecordError};
use crate::ObjectChanges;

const NOTE: &str = r#"{"type":"note","sheetId":"s1","put":{"id":"n","cell":"A1","text":"a"}}"#;
const MEASURE: &str =
    r#"{"type":"measure","put":{"id":"m","name":"Total","tableId":"t","formula":"=1"}}"#;

/// A note works without the code. A measure is refused with nothing changed, not
/// even the note before it, and the same text is accepted once the code is there.
#[test]
fn only_an_object_on_demand_waits_for_its_code() {
    let mut document = Document::with_sheets(&["s1"]);
    let both = format!("[{NOTE},{MEASURE}]");

    let refused = document.change_from_json_with(&both, OnDemandCode::NotLoaded);
    assert_eq!(
        refused,
        Err(ChangeError::Unreadable(RecordError::NotLoaded))
    );
    assert_eq!(document.objects().all().count(), 0);

    let note = format!("[{NOTE}]");
    let undo = document.change_from_json_with(&note, OnDemandCode::NotLoaded);
    document.change(undo.unwrap().into()).unwrap();

    let accepted = document.change_from_json_with(&both, OnDemandCode::Loaded);
    assert!(accepted.is_ok(), "{accepted:?}");
    assert_eq!(document.objects().all().count(), 2);
}

/// Other people's edits move the lock from the start.
#[test]
fn a_protected_range_with_a_lock_does_not_wait_for_the_code() {
    let mut document = Document::with_sheets(&["s1"]);
    let locked = r#"[{"type":"protectedRange","sheetId":"s1","put":{"id":"r","areas":["A2:B9"],"lockedWhen":"=$B2>1"}}]"#;

    assert!(document
        .change_from_json_with(locked, OnDemandCode::NotLoaded)
        .is_ok());
}

#[test]
fn an_object_on_demand_is_equal_to_its_clone_and_reads_back_from_its_text() {
    let changes: ObjectChanges = from_json(&format!("[{MEASURE}]")).unwrap();
    assert_eq!(changes.clone(), changes);
    assert_eq!(from_json(&to_json(&changes)), Ok(changes));
}
