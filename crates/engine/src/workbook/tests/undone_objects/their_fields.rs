//! I delete the edge of an object, somebody else changes another field of it, and I undo.

use sheetwrite_document::{EditResult, ObjectKey};

use super::*;

const TABLE: &str = r#"{"id":"o","name":"Sales","area":"B2:D6","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}"#;

fn change_of(object_type: &str, fields: &str) -> String {
    edit_of(
        "setObject",
        object_type,
        &format!(r#""id":"o","object":{fields}"#),
    )
}

/// With the texts that the table has as its headers.
fn start(object_type: &str, object: &str) -> Workbook {
    let mut workbook = with(object_type, object);
    write(&mut workbook, "Data!B2:D2", r#"[["Item","Units","Price"]]"#);
    workbook
}

/// What the others hear when somebody makes `theirs` in a workbook that has `mine`.
pub(super) fn sent_after(mut author: Workbook, mine: &str, theirs: &str) -> Vec<Change> {
    make(&mut author, mine);
    let mut store = author.into_store();
    let (result, made) = apply(&mut store, &format!("[{theirs}]"));
    let back = made.unwrap_or_else(|| panic!("{theirs}: {result:?}"));
    let sent = store.make_undo(&back.changes.undo).unwrap().undo;
    changes_of(&sent)
}

fn key_of_last(result: &EditResult) -> ObjectKey {
    let (key, _) = result.changed_objects.iter().last().unwrap();
    key.clone()
}

/// I insert rows, put an object there, and they change something in it. It stays when I undo
/// both, and I hear about it.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one table of edits for every kind of object"
)]
fn what_others_changed_in_my_new_object_is_never_lost() {
    let insert = r#"{"action":"insertCells","target":"Data!2:6"}"#;
    let add = |object_type: &str, object: &str| {
        edit_of("setObject", object_type, &format!(r#""object":{object}"#))
    };
    let rule = r#""areas":["B2:B6"],"condition":{"formula":"=$A2>1"}"#;
    let total = r#"{"name":"Total","target":{"cells":{"sheetId":"s1","area":"B2:B6"}}}"#;
    let query = r#"{"name":"Mine","source":{"host":{"sourceId":"form","columns":[{"id":"a","name":"A","type":"text"}]}},"steps":[],"output":{"tableId":"t1","tableName":"Rows","startCell":{"sheetId":"s1","cell":"B2"}}}"#;
    for (object_type, mine, field, theirs) in [
        (
            "note",
            add("note", r#"{"cell":"B3","text":"Mine"}"#),
            r#"{"text":"Theirs"}"#,
            "Theirs",
        ),
        (
            "link",
            add(
                "link",
                r#"{"areas":["B3"],"target":{"web":"https://example.com/"}}"#,
            ),
            r#"{"target":{"web":"https://example.com/theirs"}}"#,
            "theirs",
        ),
        (
            "validationRule",
            add(
                "validationRule",
                &format!(r#"{{{rule},"alert":{{"style":"stop"}}}}"#),
            ),
            r#"{"alert":{"style":"warning"}}"#,
            "Warning",
        ),
        (
            "conditionalFormat",
            add("conditionalFormat", &format!(r#"{{{rule},"priority":1}}"#)),
            r#"{"stop":true}"#,
            "stops_others: true",
        ),
        (
            "protectedRange",
            add("protectedRange", r#"{"areas":["B2:B6"]}"#),
            r#"{"label":"Theirs"}"#,
            "Theirs",
        ),
        (
            "name",
            add("name", total),
            r#"{"comment":"Theirs"}"#,
            "Theirs",
        ),
        (
            "table",
            r#"{"action":"createTable","target":"Data!B2:D6","hasHeaderRow":true,"name":"Sales"}"#
                .to_owned(),
            r#"{"name":"Theirs"}"#,
            "Theirs",
        ),
        (
            "savedQuery",
            format!(r#"{{"action":"setObject","type":"savedQuery","object":{query}}}"#),
            r#"{"name":"Theirs"}"#,
            "Theirs",
        ),
    ] {
        let mut workbook = empty();
        make(&mut workbook, insert);
        let key = key_of_last(&make(&mut workbook, &mine));
        let id = key.id.as_str();
        let change = if object_type == "savedQuery" {
            format!(r#"{{"action":"setObject","type":"savedQuery","id":"{id}","object":{field}}}"#)
        } else {
            edit_of(
                "setObject",
                object_type,
                &format!(r#""id":"{id}","object":{field}"#),
            )
        };
        let mut author = empty();
        make(&mut author, insert);
        workbook
            .make_confirmed(sent_after(author, &mine, &change))
            .unwrap();

        let undone = [0, 1].map(|_| workbook.undo(&UndoOptions::default()));

        let object = workbook.store.document().objects().object(&key);
        let left = format!("{object:?}");
        assert!(left.contains(theirs), "{object_type}: {left}\n{undone:?}");
        let told: Vec<_> = undone.iter().flat_map(codes).collect();
        assert!(
            told.contains(&ProblemCode::ChangedByOther),
            "{object_type}: {undone:?}"
        );
        // A query isn't on any cells, so the rows may go.
        if object_type != "savedQuery" {
            assert_eq!(undone[1].status, EditStatus::Refused, "{object_type}");
            assert!(!left.contains("#REF!"), "{object_type}: {left}");
        }
    }
}

/// They have only corrected its text, so the note may go back to where I had cut it.
#[test]
fn an_undone_cut_takes_a_note_back_with_their_text() {
    let cut = r#"{"action":"moveCells","source":"Data!B2:B3","startCell":"Data!E2"}"#;
    let mut workbook = with("note", NOTE);
    make(&mut workbook, cut);
    let change = change_of("note", r#"{"text":"Theirs"}"#);
    let sent = sent_after(with("note", NOTE), cut, &change);
    workbook.make_confirmed(sent).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(
        objects(&workbook, "note"),
        r#"[{"id":"o","cell":"B2","text":"Theirs"}]"#
    );
}

/// Mine came in place of a rule that the undo would bring back onto the same cells.
#[test]
fn an_old_rule_does_not_come_back_onto_one_that_others_changed() {
    let rule = |id: &str, formula: &str| {
        format!(
            r#"{{{id}"areas":["B3:C4"],"condition":{{"formula":"{formula}"}},"alert":{{"style":"stop"}}}}"#
        )
    };
    let start = || with("validationRule", &rule(r#""id":"o","#, "=$A3>1"));
    let remove = edit_of("removeObject", "validationRule", r#""id":"o""#);
    let object = format!(r#""object":{}"#, rule("", "=$A3>2"));
    let add = edit_of("setObject", "validationRule", &object);
    let mut workbook = start();
    make(&mut workbook, &remove);
    let key = key_of_last(&make(&mut workbook, &add));
    let field = format!(
        r#""id":"{}","object":{{"alert":{{"style":"warning"}}}}"#,
        key.id.as_str()
    );
    let mut author = start();
    make(&mut author, &remove);
    let change = edit_of("setObject", "validationRule", &field);
    workbook
        .make_confirmed(sent_after(author, &add, &change))
        .unwrap();

    let undone = [0, 1].map(|_| workbook.undo(&UndoOptions::default()));

    let left = objects(&workbook, "validationRule");
    assert_eq!(left.matches(r#""areas""#).count(), 1, "{left}\n{undone:?}");
    assert!(left.contains("warning"), "{left}");
    for result in &undone {
        assert!(
            codes(result).contains(&ProblemCode::ChangedByOther),
            "{result:?}"
        );
    }
}

/// My merge can't come back onto theirs, so I hear where theirs is.
#[test]
fn a_refused_undo_names_the_merge_in_the_way() {
    let mut workbook = with("merge", r#"{"id":"o","area":"A1:B1"}"#);
    let remove = edit_of("removeObject", "merge", r#""id":"o""#);
    make(&mut workbook, &remove);
    let their_merge = r#"{"action":"mergeCells","target":"Data!B1:C1"}"#;
    let author = with("merge", r#"{"id":"o","area":"A1:B1"}"#);
    workbook
        .make_confirmed(sent_after(author, &remove, their_merge))
        .unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused, "{undone:?}");
    let place = undone.problems[0]
        .location
        .as_ref()
        .map(ToString::to_string);
    assert_eq!(place.as_deref(), Some("Data!B1:C1"), "{undone:?}");
}

#[test]
fn an_edge_comes_back_and_their_field_stays() {
    let cut = |source: &str, to: &str| {
        format!(r#"{{"action":"moveCells","source":"Data!{source}","startCell":"Data!{to}"}}"#)
    };
    let last_row = || {
        vec![
            delete("6:6"),
            pull("B6:D6", "up"),
            cut("B5:B6", "F5"),
            cut("B4", "F4"),
            cut("B2:B6", "F2"),
            cut("B2:D6", "B9"),
            cut("F1:F5", "B2"),
        ]
    };
    for (object_type, object, mine, field, theirs, area) in [
        (
            "table",
            TABLE,
            [last_row(), vec![delete("B:B"), delete("D:D")]].concat(),
            r#"{"name":"Orders"}"#,
            r#""name":"Orders""#,
            r#""area":"B2:D6""#,
        ),
        (
            "validationRule",
            r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=B2>1"},"alert":{"style":"stop"}}"#,
            last_row(),
            r#"{"alert":{"style":"warning"}}"#,
            "warning",
            r#""areas":["B2:B6"]"#,
        ),
        (
            "conditionalFormat",
            r#"{"id":"o","areas":["B2:B6"],"priority":1,"condition":{"formula":"=B2>1"},"style":{}}"#,
            last_row(),
            r#"{"stop":true}"#,
            r#""stop":true"#,
            r#""areas":["B2:B6"]"#,
        ),
        (
            "name",
            r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"B2:B6"}}}"#,
            last_row(),
            r#"{"comment":"Theirs"}"#,
            "Theirs",
            r#""area":"B2:B6""#,
        ),
    ] {
        for edit in mine {
            let mut workbook = start(object_type, object);
            make(&mut workbook, &edit);
            let change = change_of(object_type, field);
            let sent = sent_after(start(object_type, object), &edit, &change);
            workbook.make_confirmed(sent).unwrap();

            let undone = workbook.undo(&UndoOptions::default());

            let message = format!("{object_type} after {edit}: {undone:?}");
            let left = objects(&workbook, object_type);
            assert_eq!(undone.status, EditStatus::Changed, "{message}");
            assert!(left.contains(theirs), "{message}\n{left}");
            assert!(left.contains(area), "{message}\n{left}");

            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(codes(&redone), [ProblemCode::ChangedByOther], "{message}");
            assert_eq!(objects(&workbook, object_type), left, "{message}");
        }
    }
}

/// The sum followed their cut. A redo with its own text would show 0 without a word.
#[test]
fn a_redo_leaves_a_sum_that_others_have_moved() {
    let sum_of = |workbook: &Workbook| {
        let store = workbook.store();
        (formula_text(store, 0, 0, 7), store.get_cell(0, 0, 7).num())
    };
    for row in [4, 5, 7] {
        let start = || {
            let mut workbook = with("note", r#"{"id":"n","cell":"H9","text":"Far away"}"#);
            write(&mut workbook, "Data!B4:B7", "[[2],[3],[5],[7]]");
            write(&mut workbook, "Data!H1", r#"[[{"formula":"=SUM(B4:B7)"}]]"#);
            workbook
        };
        let mine = delete(&format!("{row}:{row}"));
        let their_cut = r#"{"action":"moveCells","source":"Data!B4:B6","startCell":"Data!B9"}"#;
        let mut workbook = start();
        make(&mut workbook, &mine);
        let sent = sent_after(start(), &mine, their_cut);
        workbook.make_confirmed(sent).unwrap();
        workbook.undo(&UndoOptions::default());
        let undone = sum_of(&workbook);

        let redone = workbook.redo(&UndoOptions::default());

        assert_eq!(codes(&redone), [ProblemCode::ChangedByOther], "{mine}");
        assert_eq!(sum_of(&workbook), undone, "{mine}");
    }
}

/// My cut takes the rule along that it was pasted over, and brings it back.
#[test]
fn a_rule_that_i_pasted_over_comes_back_beside_any_edit_of_others() {
    let rule =
        r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=B2>1"},"alert":{"style":"stop"}}"#;
    for source in ["F1:F5", "F1:F2"] {
        for (theirs, is_of_rule) in [
            (
                r#"{"action":"writeCells","target":"Data!H9","values":1}"#.to_owned(),
                false,
            ),
            (
                change_of("validationRule", r#"{"alert":{"style":"warning"}}"#),
                true,
            ),
        ] {
            let mine = format!(
                r#"{{"action":"moveCells","source":"Data!{source}","startCell":"Data!B2"}}"#
            );
            let mut workbook = start("validationRule", rule);
            let before = objects(&workbook, "validationRule");
            make(&mut workbook, &mine);
            let sent = sent_after(start("validationRule", rule), &mine, &theirs);
            workbook.make_confirmed(sent).unwrap();

            let undone = workbook.undo(&UndoOptions::default());

            assert_eq!(codes(&undone), [], "{mine} | {theirs}");
            let left = objects(&workbook, "validationRule");
            assert!(left.contains(r#""areas":["B2:B6"]"#), "{left}");
            assert!(left.contains(r#""formula":"=B2>1""#), "{left}");
            assert_eq!(left.contains("warning"), is_of_rule, "{left}");
            assert_eq!(left == before, !is_of_rule, "{left}");
        }
    }
}

/// Both have changed where the table is, so theirs stays, and I hear that mine is gone.
#[test]
fn an_undo_says_when_both_have_changed_the_same_part() {
    let resize = r#"{"action":"resizeTable","name":"Sales","target":"Data!B2:C5"}"#;
    for mine in [delete("6:6"), pull("B6:D6", "up")] {
        let mut workbook = start("table", TABLE);
        make(&mut workbook, &mine);
        let sent = sent_after(start("table", TABLE), &mine, resize);
        workbook.make_confirmed(sent).unwrap();

        let undone = workbook.undo(&UndoOptions::default());

        let left = objects(&workbook, "table");
        assert!(left.contains(r#""area":"B2:C5""#), "{mine}: {left}");
        let told = codes(&undone);
        assert!(
            told.contains(&ProblemCode::ChangedByOther),
            "{mine}: {undone:?}"
        );
    }
}
