use super::{add_object, apply, change_object, check, codes, put, remove_object, store, write};
use crate::store::CellStore;

/// Data!A1:B3 with the header Units, whose own rule and the cell D1 read the table.
fn store_with_table() -> CellStore {
    let mut store = store();
    let cells = r#"[{"action":"writeCells","target":"Data!A1:B3","values":[["Item","Units"],["pen",2],["pad",3]]}]"#;
    assert_eq!(codes(&apply(&mut store, cells).0), []);
    put(
        &mut store,
        &[
            (
                "table",
                r#"{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units","formula":"=SUM(Sales[Units])"}]}"#,
            ),
            (
                "validationRule",
                r#"{"id":"v1","areas":["C1"],"condition":{"formula":"=SUM(sales[Units])>4"},"alert":{"style":"stop"}}"#,
            ),
        ],
    );
    let formula = write("Data!D1", r#"[[{"formula":"=SUM(Sales[Units])"}]]"#);
    assert_eq!(codes(&apply(&mut store, &formula).0), []);
    store
}

#[test]
fn every_formula_follows_a_table_and_a_header_to_the_new_name() {
    for (edits, expected) in [
        (
            change_object("table", "t1", r#"{"name":"Orders"}"#),
            "Orders[Units]",
        ),
        (write("Data!B1", r#"[["Pieces"]]"#), "ales[Pieces]"),
    ] {
        let mut store = store_with_table();
        let texts = |store: &CellStore| {
            let objects = ["table", "validationRule"].map(|kind| store.sheet_objects(0, kind));
            (store.formula_source(0, 0, 3), objects)
        };
        let before = texts(&store);

        let (result, made) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{edits}");
        let (cell, objects) = texts(&store);
        for text in [cell].into_iter().chain(objects) {
            assert!(
                text.as_ref().unwrap().contains(expected),
                "{edits}: {text:?}"
            );
        }

        let after = texts(&store);
        let redo = store.make_undo(&made.unwrap().changes.undo).unwrap().undo;
        assert_eq!(texts(&store), before, "undo of {edits}");
        store.make_undo(&redo).unwrap();
        assert_eq!(texts(&store), after, "redo of {edits}");
    }
}

#[test]
fn an_edit_of_a_table_names_the_action_that_changes_its_cells() {
    for (edits, hint) in [
        (
            change_object("table", "t1", r#"{"area":"A1:B4"}"#),
            "resizeTable",
        ),
        (
            change_object("table", "t1", r#"{"totals":true}"#),
            "setTableRows",
        ),
        (
            change_object(
                "table",
                "t1",
                r#"{"columns":[{"id":"a","name":"X"},{"id":"b","name":"Y"}]}"#,
            ),
            "header cells",
        ),
        (
            add_object(
                "table",
                r#"{"name":"T","area":"E1:E3","columns":[{"id":"a","name":"X"}]}"#,
            ),
            "createTable",
        ),
        (remove_object("table", "t1"), "tableToCells"),
    ] {
        let mut store = store_with_table();
        let result = check(&mut store, &edits);
        let problems = result.problems.as_slice();

        assert!(
            matches!(problems, [only] if only.hint.contains(hint)),
            "{edits}: {problems:?}"
        );
    }
}
