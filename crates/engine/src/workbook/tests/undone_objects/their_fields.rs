//! I delete the edge of an object, somebody else changes another field of it, and I undo.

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
