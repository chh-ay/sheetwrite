use crate::document::json_answers::ChangeError;
use crate::document::Document;
use crate::document::ObjectChanges;
use crate::edit::moved_cells::MadeBy;
use crate::record::OnDemandCode;
use crate::record::{from_json, to_json, RecordError};

const NOTE: &str = r#"{"type":"note","sheetId":"s1","put":{"id":"n","cell":"A1","text":"a"}}"#;
const MEASURE: &str =
    r#"{"type":"measure","put":{"id":"m","name":"Total","tableId":"t","formula":"=1"}}"#;

/// A note works without the code. A measure is refused with nothing changed, not
/// even the note before it, and the same text is accepted once the code is there.
#[test]
fn only_an_object_on_demand_waits_for_its_code() {
    let mut document = Document::with_sheets(&["s1"]);
    let both = format!("[{NOTE},{MEASURE}]");

    let refused =
        document.change_from_json_with(&both, OnDemandCode::NotLoaded, MadeBy::ThisPerson);
    assert_eq!(
        refused,
        Err(ChangeError::Unreadable(RecordError::NotLoaded))
    );
    assert_eq!(document.objects().all().count(), 0);

    let note = format!("[{NOTE}]");
    let undo = document.change_from_json_with(&note, OnDemandCode::NotLoaded, MadeBy::ThisPerson);
    document
        .change_as_this_person(undo.unwrap().into())
        .unwrap();

    let accepted = document.change_from_json_with(&both, OnDemandCode::Loaded, MadeBy::ThisPerson);
    assert!(accepted.is_ok(), "{accepted:?}");
    assert_eq!(document.objects().all().count(), 2);
}

/// Where a lock goes with an edit is known only to the code on demand.
#[test]
fn a_protected_range_waits_for_the_code_only_with_a_lock() {
    let range = |lock: &str| {
        format!(
            r#"[{{"type":"protectedRange","sheetId":"s1","put":{{"id":"r","areas":["A2:B9"]{lock}}}}}]"#
        )
    };
    let mut document = Document::with_sheets(&["s1"]);

    let locked = range(r#","lockedWhen":"=$B2>1""#);
    assert_eq!(
        document.change_from_json_with(&locked, OnDemandCode::NotLoaded, MadeBy::ThisPerson),
        Err(ChangeError::Unreadable(RecordError::NotLoaded))
    );
    assert!(document
        .change_from_json_with(&locked, OnDemandCode::Loaded, MadeBy::ThisPerson)
        .is_ok());
    assert!(document
        .change_from_json_with(&range(""), OnDemandCode::NotLoaded, MadeBy::ThisPerson)
        .is_ok());
}

#[test]
fn an_object_on_demand_is_equal_to_its_clone_and_reads_back_from_its_text() {
    let changes: ObjectChanges = from_json(&format!("[{MEASURE}]")).unwrap();
    assert_eq!(changes.clone(), changes);
    assert_eq!(from_json(&to_json(&changes)), Ok(changes));
}
