use crate::document::Document;
use crate::record::to_json;

#[test]
fn a_protected_workbook_is_written_as_it_was_read_and_undo_takes_it_back() {
    let mut document = Document::with_sheets(&["s1"]);
    let before = document.clone();
    let protect = r#"[{"type":"workbookSettings","put":{"protection":{"locksSheets":true}}}]"#;

    let undo = document.change_from_json(protect).unwrap();
    assert_eq!(
        to_json(&undo),
        r#"[{"type":"workbookSettings","put":{"protection":null}}]"#
    );
    assert_ne!(document, before);
    let again = document.change_from_json(protect).unwrap();
    assert!(again.is_empty());

    let redo = document.change_from_json(&to_json(&undo)).unwrap();
    assert_eq!(document, before);
    assert_eq!(to_json(&redo), protect);
}
