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

#[test]
fn settings_of_the_calculation_are_written_as_they_were_read() {
    let mut document = Document::with_sheets(&["s1"]);
    let before = document.clone();
    let iterates = r#"[{"type":"workbookSettings","put":{"calculation":{"iterates":true,"maxIterations":32767,"maxChange":0}}}]"#;

    let undo = document.change_from_json(iterates).unwrap();
    let redo = document.change_from_json(&to_json(&undo)).unwrap();

    assert_eq!(document, before);
    assert_eq!(to_json(&redo), iterates);
}

#[test]
fn a_change_of_the_workbook_has_exactly_one_setting_within_the_limits() {
    let calculation = |iterations: u32, change: &str| {
        format!(
            r#"{{"calculation":{{"iterates":true,"maxIterations":{iterations},"maxChange":{change}}}}}"#
        )
    };
    for put in [
        "{}".to_owned(),
        r#"{"protection":null,"calculation":{"iterates":true,"maxIterations":1,"maxChange":1}}"#
            .to_owned(),
        calculation(0, "1"),
        calculation(32_768, "1"),
        calculation(1, "-1"),
    ] {
        let change = format!(r#"[{{"type":"workbookSettings","put":{put}}}]"#);
        let mut document = Document::with_sheets(&["s1"]);
        assert!(document.change_from_json(&change).is_err(), "{put}");
    }
}
