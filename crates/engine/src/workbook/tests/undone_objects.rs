use sheetwrite_document::{EditStatus, ProblemCode, UndoOptions};

use super::{codes, empty, make, protect, skipping, write};
use crate::workbook::Workbook;

const NOTE: &str = r#"{"id":"o","cell":"B2","text":"Old"}"#;
const LINK: &str = r#"{"id":"o","areas":["B2"],"target":{"web":"https://example.com/"}}"#;
const RULE: &str =
    r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=$A2>1"},"alert":{"style":"stop"}}"#;

fn with(object_type: &str, object: &str) -> Workbook {
    let mut workbook = empty();
    let put = format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{object}}}]"#);
    let answer = workbook.store.change_objects(&put);
    assert!(!answer.contains("\"code\""), "{answer}");
    workbook
}

fn objects(workbook: &Workbook, object_type: &str) -> String {
    workbook.store.sheet_objects(0, object_type).unwrap()
}

fn edit_of(action: &str, object_type: &str, rest: &str) -> String {
    format!(r#"{{"action":"{action}","sheetName":"Data","type":"{object_type}",{rest}}}"#)
}

#[expect(
    clippy::too_many_lines,
    reason = "one table of edits for every kind of object"
)]
#[test]
fn edits_of_objects_are_undone_and_redone() {
    let changed_rule = r#""id":"o","object":{"condition":{"formula":"=$A2>5"}}"#;
    for (object_type, object, edit) in [
        (
            "note",
            NOTE,
            edit_of(
                "setObject",
                "note",
                r#""object":{"cell":"C3","text":"New"}"#,
            ),
        ),
        (
            "note",
            NOTE,
            edit_of("setObject", "note", r#""id":"o","object":{"text":"New"}"#),
        ),
        ("note", NOTE, edit_of("removeObject", "note", r#""id":"o""#)),
        ("link", LINK, edit_of("removeObject", "link", r#""id":"o""#)),
        (
            "link",
            LINK,
            r#"{"action":"clearCells","target":"Data!B2"}"#.to_owned(),
        ),
        (
            "validationRule",
            RULE,
            edit_of("setObject", "validationRule", changed_rule),
        ),
        (
            "validationRule",
            RULE,
            r#"{"action":"clearCells","target":"Data!B2","parts":["validationRules"]}"#.to_owned(),
        ),
        (
            "merge",
            r#"{"id":"o","area":"B2:C3"}"#,
            edit_of("removeObject", "merge", r#""id":"o""#),
        ),
        // `moved-merge-parts`: a row that lands inside takes the merge apart in Excel.
        (
            "merge",
            r#"{"id":"o","area":"B2:C3"}"#,
            r#"{"action":"moveCells","source":"Data!6:6","startCell":"Data!A3","destinationMode":"insert"}"#
                .to_owned(),
        ),
        (
            "protectedRange",
            r#"{"id":"o","areas":["B2"]}"#,
            edit_of("removeObject", "protectedRange", r#""id":"o""#),
        ),
        (
            "name",
            r#"{"id":"o","name":"Whole","target":{"cells":{"sheetId":"s1","area":"B:B"}}}"#,
            r#"{"action":"deleteCells","target":"Data!B:C"}"#.to_owned(),
        ),
        (
            "name",
            r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"A1:A3"}}}"#,
            r#"{"action":"deleteCells","target":"Data!1:1"}"#.to_owned(),
        ),
        (
            "name",
            r#"{"id":"o","name":"Far","target":{"cells":{"sheetId":"s1","area":"A5:D86"}}}"#,
            r#"{"action":"deleteCells","target":"Data!C:E"}"#.to_owned(),
        ),
        (
            "name",
            r#"{"id":"o","name":"Far","target":{"cells":{"sheetId":"s1","area":"A10:D91"}}}"#,
            r#"{"action":"moveCells","source":"Data!10:11","startCell":"Data!A4","destinationMode":"insert"}"#
                .to_owned(),
        ),
        (
            "protectedRange",
            r#"{"id":"o","areas":["B2"]}"#,
            edit_of("setObject", "protectedRange", r#""object":{"areas":["C3"]}"#),
        ),
    ] {
        let mut workbook = with(object_type, object);
        let before = objects(&workbook, object_type);
        let made = make(&mut workbook, &edit);
        assert!(!made.changed_objects.is_empty(), "{edit}");
        let after = objects(&workbook, object_type);
        assert_ne!(after, before, "{edit}");

        for _ in 0..2 {
            let undone = workbook.undo(&UndoOptions::default());
            assert_eq!(undone.status, EditStatus::Changed, "{edit}: {undone:?}");
            assert!(!undone.changed_objects.is_empty(), "{edit}");
            assert_eq!(objects(&workbook, object_type), before, "{edit}");

            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(redone.status, EditStatus::Changed, "{edit}: {redone:?}");
            assert_eq!(objects(&workbook, object_type), after, "{edit}");
        }
    }
}

/// The name is the same before and after the edit, but not between its two parts.
#[test]
fn a_name_that_an_edit_changes_and_changes_back_stays_right() {
    let name = r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"A1:A3"}}}"#;
    let edits = r#"{"action":"deleteCells","target":"Data!1:1"},
        {"action":"setObject","sheetName":"Data","type":"name","id":"o","object":{"target":{"cells":{"sheetId":"s1","area":"A1:A3"}}}}"#;
    let mut workbook = with("name", name);
    let before = objects(&workbook, "name");
    make(&mut workbook, edits);
    assert_eq!(objects(&workbook, "name"), before);

    for _ in 0..2 {
        workbook.undo(&UndoOptions::default());
        assert_eq!(objects(&workbook, "name"), before, "undone");
        workbook.redo(&UndoOptions::default());
        assert_eq!(objects(&workbook, "name"), before, "redone");
    }
}

/// Somebody closes a cell after the edit.
#[test]
fn an_undo_asks_the_locks_of_the_cells_that_it_gives_to_an_object() {
    let clear = r#"{"action":"clearCells","target":"Data!B4","parts":["validationRules"]}"#;
    let remove = edit_of("removeObject", "validationRule", r#""id":"o""#);
    let change = edit_of(
        "setObject",
        "validationRule",
        r#""id":"o","object":{"condition":{"formula":"=$A2>5"}}"#,
    );

    for (edit, closed, status) in [
        (clear, "B4", EditStatus::Unchanged),
        // The rule had this cell all the time.
        (clear, "B5", EditStatus::Changed),
        (remove.as_str(), "B5", EditStatus::Unchanged),
        (change.as_str(), "B5", EditStatus::Unchanged),
    ] {
        let mut workbook = with("validationRule", RULE);
        make(&mut workbook, edit);
        let after = objects(&workbook, "validationRule");
        protect(
            &mut workbook,
            &format!(r#"{{"id":"r","areas":["{closed}"]}}"#),
        );

        let undone = workbook.undo(&skipping());

        assert_eq!(undone.status, status, "{edit} with {closed}: {undone:?}");
        if status == EditStatus::Unchanged {
            assert_eq!(codes(&undone), [ProblemCode::Protected], "{edit}");
            assert_eq!(objects(&workbook, "validationRule"), after, "{edit}");
        }
    }
}

/// The object isn't part of the move that stands behind it in the step.
#[test]
fn an_object_beside_a_move_is_asked_for_itself() {
    let edits = format!(
        r#"{},{{"action":"insertCells","target":"Data!1:1"}}"#,
        edit_of("removeObject", "link", r#""id":"o""#)
    );
    let mut workbook = with("link", LINK);
    make(&mut workbook, &edits);
    protect(&mut workbook, r#"{"id":"r","areas":["B3"]}"#);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::Protected]);
    assert_eq!(objects(&workbook, "link"), "[]");
}

#[test]
fn objects_that_only_followed_a_move_ask_nothing() {
    let mut workbook = with("note", NOTE);
    let before = objects(&workbook, "note");
    write(&mut workbook, "Data!A1", "1");
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    assert_eq!(objects(&workbook, "note"), "[]");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(objects(&workbook, "note"), before);
}
