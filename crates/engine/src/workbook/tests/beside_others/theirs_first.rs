//! What somebody else has put there since decides what of mine comes back.

use super::*;

/// Nobody would see their value under the merge, and a sum would still count it. In the first
/// cell of the merge it stays in sight.
#[test]
fn a_merge_does_not_come_back_over_somebody_elses_value() {
    let merge = r#"{"action":"mergeCells","target":"Data!A1:B2"}"#;
    for (place, is_held) in [((1, 1), true), ((0, 0), false), ((2, 1), false)] {
        for is_redo in [true, false] {
            let mut workbook = empty();
            let theirs = Content::Number(9.0);
            let back = if is_redo {
                make(&mut workbook, merge);
                workbook.undo(&UndoOptions::default());
                write_as_other(&mut workbook, place, theirs);
                workbook.redo(&UndoOptions::default())
            } else {
                let json = r#"{"id":"m","area":"A1:B2"}"#;
                put_as_other(&mut workbook, "merge", json);
                let remove =
                    r#"{"action":"removeObject","sheetName":"Data","type":"merge","id":"m"}"#;
                make(&mut workbook, remove);
                write_as_other(&mut workbook, place, theirs);
                workbook.undo(&UndoOptions::default())
            };

            let merges = workbook.store().sheet_objects(0, "merge").unwrap();
            assert_eq!(
                merges == "[]",
                is_held,
                "{place:?} redo {is_redo}: {back:?}"
            );
            assert_eq!(number(&workbook, 0, place.0, place.1), 9.0, "{back:?}");
            if is_held {
                assert_eq!(codes(&back), [ProblemCode::ChangedByOther]);
                assert_eq!(places_named(&back), [("Data!B2".to_owned(), 1)]);
            }
        }
    }
}

/// A header cell and the name of its column are one thing in Excel.
#[test]
fn a_column_is_called_what_somebody_else_wrote_into_its_header() {
    for my_edit in [
        r#"{"action":"setTableRows","name":"Sales","header":false}"#,
        r#"{"action":"tableToCells","name":"Sales"}"#,
    ] {
        let mut workbook = empty();
        write(
            &mut workbook,
            "Data!A1:B3",
            r#"[["Item","Units"],["a",1],["b",2]]"#,
        );
        make(
            &mut workbook,
            r#"{"action":"createTable","target":"Data!A1:B3","hasHeaderRow":true,"name":"Sales"}"#,
        );
        write(
            &mut workbook,
            "Data!D1",
            r#"[[{"formula":"=SUM(Sales[Units])"}]]"#,
        );
        make(&mut workbook, my_edit);
        write_as_other(&mut workbook, (0, 1), Content::Number(41.0));

        workbook.undo(&UndoOptions::default());

        let store = workbook.store();
        let tables = store.sheet_objects(0, "table").unwrap();
        assert!(tables.contains(r#""name":"41""#), "{my_edit} {tables}");
        let header = store.get_cell(0, 0, 1).string();
        assert_eq!(header.as_deref(), Some("41"), "{my_edit}");
        assert_eq!(formula(&workbook, 0, 3), "=SUM(Sales[41])", "{my_edit}");
        assert_eq!(workbook.store().get_cell(0, 0, 3).num(), 3.0, "{my_edit}");
    }
}

/// A cell has one validation rule at most. Theirs is newer.
#[test]
fn my_rule_comes_back_without_the_cells_of_somebody_elses_rule() {
    let rule = |id: &str, area: &str| {
        format!(
            r#"{{"id":"{id}","areas":["{area}"],"condition":{{"formula":"=TRUE"}},"alert":{{"style":"stop"}}}}"#
        )
    };
    let edit = |action: &str, rest: &str| {
        format!(
            r#"{{"action":"{action}","sheetName":"Data","type":"validationRule","id":"mine"{rest}}}"#
        )
    };
    for my_edit in [
        edit("removeObject", ""),
        edit("setObject", r#","object":{"areas":["A1:A2"]}"#),
    ] {
        let mut workbook = empty();
        put_as_other(&mut workbook, "validationRule", &rule("mine", "B2:B6"));
        make(&mut workbook, &my_edit);
        put_as_other(&mut workbook, "validationRule", &rule("theirs", "B4:B8"));

        let undone = workbook.undo(&UndoOptions::default());

        let rules = workbook.store().sheet_objects(0, "validationRule").unwrap();
        assert!(rules.contains(r#""areas":["B2:B3"]"#), "{rules} {undone:?}");
        assert!(rules.contains(r#""areas":["B4:B8"]"#), "{rules}");
    }
}
