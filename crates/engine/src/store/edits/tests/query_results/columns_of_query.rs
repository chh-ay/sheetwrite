//! Which columns of its table a refresh may overwrite.

use super::*;

/// A person's own column can have the name of one in the result, so a header never says that a
/// column is the query's.
#[test]
fn a_query_that_lost_its_columns_overwrites_nothing() {
    let set_output = |output: &str| {
        format!(
            r#"{{"action":"setObject","type":"savedQuery","id":"q1","object":{{"output":{output}}}}}"#
        )
    };
    let load_to = |table: &str, cell: &str| {
        set_output(&format!(
            r#"{{"tableId":"{table}","tableName":"Lunch","startCell":{{"sheetId":"s1","cell":"{cell}"}}}}"#
        ))
    };
    let (nowhere, back) = (set_output("null"), load_to("t1", "B2"));

    for lost in [
        vec![format!("[{nowhere}]"), format!("[{back}]")],
        vec![format!("[{nowhere},{back}]")],
        // A workbook that was saved without them.
        Vec::new(),
    ] {
        let mut store = store_with_result();
        made(&mut store, &write("Data!D2", r#"[["Food"]]"#));
        let own = r#"[["Meal"],["personal"],["private"]]"#;
        made(&mut store, &write("Data!E2:E4", own));
        made(&mut store, &resize("B2:E4"));
        for edits in &lost {
            made(&mut store, edits);
        }
        if lost.is_empty() {
            let answer = store.change_objects(&format!("[{}]", save("a")));
            assert!(!answer.contains("\"code\""), "{answer}");
        }

        let before = whole_store(&store);
        let refused = apply(&mut store, &refresh(&NAMES, TWO_ROWS)).0;
        let expected = [(ProblemCode::InvalidEdit, "Data!B2:E4".to_owned())];
        assert_eq!(codes(&refused), expected, "{lost:?}");
        assert_eq!(whole_store(&store), before, "{lost:?}");

        made(&mut store, &format!("[{}]", load_to("t2", "B7")));
        made(&mut store, &refresh(&NAMES, TWO_ROWS));
        let shown = [
            " Name Class Food Meal",
            " Ana 2b Soup personal",
            " Ben 2a Rice private",
            "",
            "",
            " Name Class Meal",
            " Ana 2b Soup",
            " Ben 2a Rice",
        ];
        assert_eq!(grid(&store), shown, "{lost:?}");
    }
}

#[test]
fn only_a_refresh_says_which_columns_belong_to_the_query() {
    let mut store = store_with_result();
    let before = whole_store(&store);
    for (object_type, id, sheet, object) in [
        (
            "savedQuery",
            "q1",
            "",
            r#"{"output":{"tableId":"t1","tableName":"Signups","startCell":{"sheetId":"s1","cell":"B2"}}}"#,
        ),
        (
            "savedQuery",
            "q1",
            "",
            r#"{"output":{"tableId":"t1","tableName":"Signups","startCell":{"sheetId":"s1","cell":"B2"},"columns":[{"name":"Name","columnId":"c9"}]}}"#,
        ),
        (
            "table",
            "t1",
            r#""sheetName":"Data","#,
            r#"{"lastRemovedNumber":9}"#,
        ),
    ] {
        let edit = format!(
            r#"[{{"action":"setObject",{sheet}"type":"{object_type}","id":"{id}","object":{object}}}]"#
        );
        let (result, _) = apply(&mut store, &edit);
        let found: Vec<_> = codes(&result).into_iter().map(|(code, _)| code).collect();
        assert_eq!(found, [ProblemCode::InvalidEdit], "{edit}");
        assert_eq!(whole_store(&store), before, "{edit}");
    }

    let renamed =
        r#"[{"action":"setObject","type":"savedQuery","id":"q1","object":{"name":"Meals"}}]"#;
    made(&mut store, renamed);
}
