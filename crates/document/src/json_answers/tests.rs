use super::{change_answer, objects_answer, refusal_answer};
use crate::document::Document;
use crate::ids::SheetId;

const NOTE: &str = r#"[{"type":"note","sheetId":"s1","put":{"id":"n1","cell":{"rowIndex":0,"columnIndex":0},"text":"a"}}]"#;

#[test]
fn an_answer_holds_what_changed_and_how_to_undo_it() {
    let mut document = Document::default();
    let undo = document.change_from_json(NOTE).unwrap();
    assert_eq!(
        change_answer(&undo, &undo),
        r#"{"changed":[{"type":"note","sheetId":"s1"}],"undo":[{"type":"note","sheetId":"s1","remove":"n1"}]}"#
    );

    let same = document.change_from_json(NOTE).unwrap();
    assert_eq!(change_answer(&same, &same), r#"{"changed":[],"undo":[]}"#);
}

#[test]
fn a_refusal_names_the_object_or_the_field() {
    let mut document = Document::default();
    document.change_from_json(NOTE).unwrap();

    let mut refusal = |changes: &str| {
        let error = document.change_from_json(changes).unwrap_err();
        refusal_answer(&error)
    };

    assert_eq!(
        refusal(&NOTE.replace("n1", "n2")),
        r#"{"refused":{"code":"cell-has-note","type":"note","sheetId":"s1","id":"n1"}}"#
    );
    assert_eq!(
        refusal(&NOTE.replace(r#""text":"a""#, r#""text":"""#)),
        r#"{"refused":{"code":"invalid-field","field":"[0].put.text"}}"#
    );
    assert_eq!(refusal("[{"), r#"{"refused":{"code":"not-json"}}"#);
}

#[test]
fn a_list_holds_the_objects_of_one_type_and_sheet() {
    let mut document = Document::default();
    document.change_from_json(NOTE).unwrap();

    let list = |sheet_id: &str, object_type: &str| {
        objects_answer(
            &document,
            Some(&SheetId::new(sheet_id).unwrap()),
            object_type,
        )
    };

    let note = r#"[{"id":"n1","cell":{"rowIndex":0,"columnIndex":0},"text":"a"}]"#;
    assert_eq!(list("s1", "note").as_deref(), Some(note));
    assert_eq!(list("s2", "note").as_deref(), Some("[]"));
    assert_eq!(list("s1", "picture"), None);
    assert_eq!(
        objects_answer(&document, None, "note").as_deref(),
        Some("[]")
    );
}
