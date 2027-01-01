use sheetwrite_document::{from_json, MadeBy, ProblemCode, Table};

use super::object_edits::{add_object, change_object, remove_object};
use super::{apply, check, codes, put, store, without_numbers, write};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::tests::support::{formula_text, string};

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

/// A refreshed query brings its columns anew.
#[test]
fn a_formula_goes_on_reading_a_column_whose_name_comes_again() {
    let mut store = store_with_table();
    for (names, expected) in [
        (&["Guest", "Units"][..], "=SUM(Sales[Units])"),
        (&["Units"], "=SUM(Sales[Units])"),
        (&["Guest"], "=SUM(#REF!)"),
    ] {
        let listed = store.sheet_objects(0, "table").unwrap();
        let only = listed.trim_start_matches('[').trim_end_matches(']');
        let table: Table = from_json(only).unwrap();
        let renewed = table.with_columns_named(names).unwrap();
        let set = store.put_table(SheetHandle::from_raw(0), renewed, MadeBy::ThisPerson);
        assert_eq!(set, Ok(()));
        assert_eq!(formula_text(&store, 0, 0, 3), expected);
    }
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
            let [table, rule] =
                ["table", "validationRule"].map(|kind| store.sheet_objects(0, kind));
            [store.formula_source(0, 0, 3), table, rule]
        };
        let before = texts(&store);

        let (result, made) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{edits}");
        for text in texts(&store) {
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

/// A formula shows the name, and typed again it would read the cell instead.
#[test]
fn a_table_cannot_be_renamed_to_what_reads_as_something_else() {
    let mut store = store_with_table();
    for name in ["A2", "R1C1", "TRUE", "My table", "1st"] {
        let edits = change_object("table", "t1", &format!(r#"{{"name":"{name}"}}"#));

        let (result, made) = apply(&mut store, &edits);

        let found: Vec<_> = codes(&result).into_iter().map(|(code, _)| code).collect();
        assert_eq!(found, [ProblemCode::InvalidEdit], "{name}");
        assert!(made.is_none(), "{name}");
        assert_eq!(formula_text(&store, 0, 0, 3), "=SUM(Sales[Units])");
    }
}

/// Excel opens such a file, though its own dialog refuses the name.
#[test]
fn a_table_keeps_a_name_from_a_file_when_something_else_changes() {
    let mut store = store();
    let table =
        r#"{"id":"t1","name":"My table","area":"A1:A3","columns":[{"id":"a","name":"Item"}]}"#;
    put(&mut store, &[("table", table)]);

    let style = r#"{"style":{"name":"TableStyleLight1"}}"#;
    let (result, _) = apply(&mut store, &change_object("table", "t1", style));

    assert_eq!(codes(&result), []);
    let changed = store.sheet_objects(0, "table").unwrap();
    assert!(changed.contains("My table") && changed.contains("TableStyleLight1"));
}

fn resize(name: &str, target: &str) -> String {
    format!(r#"[{{"action":"resizeTable","name":"{name}","target":"{target}"}}]"#)
}

#[test]
fn a_resized_table_shows_the_names_of_its_columns_and_formulas_follow() {
    for (target, header, read_by_formula) in [
        ("A1:B5", r#"["Item","Units"]"#, "=SUM(Sales[Units])"),
        (
            "A1:C3",
            r#"["Item","Units","Column1"]"#,
            "=SUM(Sales[Units])",
        ),
        ("data!A1:A3", r#"["Item","Units"]"#, "=SUM(#REF!)"),
        ("B1:B3", r#"["Item","Units"]"#, "=SUM(Sales[Units])"),
    ] {
        let mut store = store_with_table();
        let state = |store: &CellStore| {
            let table = store.sheet_objects(0, "table");
            let but_for_number = table.map(|json| without_numbers(&json));
            (but_for_number, store.formula_source(0, 0, 3))
        };
        let before = state(&store);

        let (result, made) = apply(&mut store, &resize("sales", target));

        assert_eq!(codes(&result), [], "{target}");
        let after = state(&store);
        let area = target.trim_start_matches("data!");
        assert!(
            after.0.as_ref().unwrap().contains(&format!("\"{area}\"")),
            "{target}: {after:?}"
        );
        assert_eq!(after.1.as_deref(), Some(read_by_formula), "{target}");
        let same = write("Data!A1", &format!("[{header}]"));
        assert_eq!(
            codes(&check(&mut store, &same)),
            [(ProblemCode::NoChange, "Data!A1".to_owned())],
            "{target}"
        );

        let redo = store.make_undo(&made.unwrap().changes.undo).unwrap().undo;
        assert_eq!(state(&store), before, "undo to {target}");
        store.make_undo(&redo).unwrap();
        assert_eq!(state(&store), after, "redo to {target}");
    }
}

#[test]
fn a_cell_that_becomes_a_header_holds_the_text_that_it_showed() {
    for (content, code, expected) in [
        (write("Data!C1", "[[2024]]"), "General", "2024"),
        (
            write("Data!C1", r#"[[{"formula":"=1+1"}]]"#),
            "General",
            "2",
        ),
        (write("Data!C1", "[[true]]"), "0.00", "TRUE"),
        (
            write("Data!C1", r##"[[{"error":"#DIV/0!"}]]"##),
            "0.00",
            "#DIV/0!",
        ),
        (write("Data!C1", "[[45293]]"), "m/d/yyyy", "1/2/2024"),
        (write("Data!C1", "[[45293]]"), "dddd", "Tuesday"),
        (write("Data!C1", "[[0.5]]"), "0%", "50%"),
        (write("Data!C1", "[[1234.5]]"), "$#,##0.00", "$1,234.50"),
        (write("Data!C1", "[[1.23456]]"), "0.00", "1.23"),
    ] {
        let mut store = store_with_table();
        assert_eq!(codes(&apply(&mut store, &content).0), []);
        if code != "General" {
            let format = format!(
                r#"[{{"action":"setCellStyle","target":"Data!C1","style":{{"numberFormat":{{"code":"{code}"}}}}}}]"#
            );
            assert_eq!(codes(&apply(&mut store, &format).0), []);
        }

        let (result, made) = apply(&mut store, &resize("Sales", "A1:C3"));

        assert_eq!(codes(&result), [], "{content}");
        let header = |store: &CellStore| {
            let text = string(store, 0, 0, 2);
            (text, store.formula_source(0, 0, 2))
        };
        assert_eq!(header(&store), (Some(expected.to_owned()), None));
        let table = store.sheet_objects(0, "table").unwrap();
        assert!(table.contains(&format!("\"name\":\"{expected}\"")));

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        let again = check(&mut store, &content);
        let same = (ProblemCode::NoChange, "Data!C1".to_owned());
        assert_eq!(codes(&again), [same], "undo of {content}");
    }
}

#[test]
fn the_totals_row_goes_to_the_end_of_a_longer_table() {
    let mut store = store_with_table();
    put(
        &mut store,
        &[(
            "table",
            r#"{"id":"t1","name":"Sales","area":"A1:B4","totals":true,"columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"}]}"#,
        )],
    );
    let cells = write(
        "Data!A4:B4",
        r#"[["Total",{"formula":"=SUBTOTAL(109,Sales[Units])"}]]"#,
    );
    assert_eq!(codes(&apply(&mut store, &cells).0), []);
    let totals = |store: &CellStore| [3, 5].map(|row| store.formula_source(0, row, 1));
    let before = totals(&store);

    // Without the totals row, or over something that stands there.
    let beside = write("Data!A7", r#"[["stays"]]"#);
    assert_eq!(codes(&apply(&mut store, &beside).0), []);
    for (target, place) in [("A1:B3", "A1:B3"), ("A1:B7", "Data!A7:B7")] {
        let refused = check(&mut store, &resize("Sales", target));
        let expected = (ProblemCode::InvalidEdit, place.to_owned());
        assert_eq!(codes(&refused), [expected], "{target}");
    }

    let (result, made) = apply(&mut store, &resize("Sales", "A1:B6"));

    assert_eq!(codes(&result), []);
    let after = totals(&store);
    let subtotal = Some("=SUBTOTAL(109,Sales[Units])".to_owned());
    assert_eq!(after, [None, subtotal]);
    let redo = store.make_undo(&made.unwrap().changes.undo).unwrap().undo;
    assert_eq!(totals(&store), before);
    store.make_undo(&redo).unwrap();
    assert_eq!(totals(&store), after);
}

#[test]
fn a_table_that_cant_be_resized_stays_as_it_is() {
    for (name, target, code, place) in [
        ("Orders", "A1:B5", ProblemCode::ObjectNotFound, ""),
        ("Sales", "A2:B5", ProblemCode::InvalidEdit, "A2:B5"),
        ("Sales", "A1:B1", ProblemCode::InvalidEdit, "Data!A1:B1"),
        ("Sales", "E1:F3", ProblemCode::InvalidEdit, "Data!E1:F3"),
        (
            "Sales",
            "A1:B2,A3:B3",
            ProblemCode::InvalidEdit,
            "A1:B2,A3:B3",
        ),
        (
            "Sales",
            "Other!A1:B5",
            ProblemCode::InvalidEdit,
            "Other!A1:B5",
        ),
    ] {
        let mut store = store_with_table();
        let before = store.sheet_objects(0, "table");

        let (result, made) = apply(&mut store, &resize(name, target));

        let expected = (code, place.to_owned());
        assert_eq!(codes(&result), [expected], "{name} to {target}");
        assert!(made.is_none(), "{name} to {target}");
        assert_eq!(store.sheet_objects(0, "table"), before);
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
