//! What Excel 16.0 (build 20625) does with cells that become a table.

use sheetwrite_document::ProblemCode;

use super::{apply, check, codes, put, store, write};
use crate::store::CellStore;
use crate::tests::support::{formula_text, number, string};

fn store_with(values: &str) -> CellStore {
    let mut store = store();
    let cells = write("Data!A1", values);
    assert_eq!(codes(&apply(&mut store, &cells).0), []);
    store
}

fn create(target: &str, more: &str) -> String {
    format!(r#"[{{"action":"createTable","target":"{target}",{more}}}]"#)
}

#[derive(Debug, PartialEq)]
struct Shown {
    cells: [String; 5],
    tables: Option<String>,
    merges: Option<String>,
}

/// The first five rows, a line for each: formulas, texts and numbers.
fn cells(store: &CellStore) -> [String; 5] {
    std::array::from_fn(|row| {
        let shown = [0, 1, 2].map(|column| {
            let formula = formula_text(store, 0, row, column);
            let value = number(store, 0, row, column);
            match string(store, 0, row, column) {
                _ if !formula.is_empty() => formula,
                Some(text) => format!("'{text}"),
                None if value.is_nan() || value == 0.0 => String::new(),
                None => value.to_string(),
            }
        });
        shown.join("|")
    })
}

fn state(store: &CellStore) -> Shown {
    let [tables, merges] = ["table", "merge"].map(|kind| store.sheet_objects(0, kind));
    Shown {
        cells: cells(store),
        tables,
        merges,
    }
}

#[test]
fn a_new_table_names_its_columns_and_makes_the_room_it_needs() {
    let filled = r#"[["Item","Units"],[1,2],[3,4],["below",9]]"#;
    for (values, target, header, expected, area) in [
        (
            filled,
            "Data!A1:B3",
            true,
            ["'Item|'Units|", "1|2|", "3|4|", "'below|9|", "||"],
            "A1:B3",
        ),
        (
            filled,
            "Data!A2:B3",
            false,
            [
                "'Item|'Units|",
                "'Column1|'Column2|",
                "1|2|",
                "3|4|",
                "'below|9|",
            ],
            "A2:B4",
        ),
        (
            filled,
            "Data!A1:B1",
            true,
            ["'Item|'Units|", "||", "1|2|", "3|4|", "'below|9|"],
            "A1:B2",
        ),
        (
            r#"[[2024,{"formula":"=1+1"},null],[1,2,3]]"#,
            "Data!A1:C2",
            true,
            ["'2024|'2|'Column1", "1|2|3", "||", "||", "||"],
            "A1:C2",
        ),
        (
            r#"[["Q1","q1","Q1"],[1,2,3]]"#,
            "Data!A1:C2",
            true,
            ["'Q1|'q12|'Q13", "1|2|3", "||", "||", "||"],
            "A1:C2",
        ),
    ] {
        let mut store = store_with(values);
        let before = state(&store);

        let edits = create(target, &format!(r#""hasHeaderRow":{header}"#));
        let (result, made) = apply(&mut store, &edits);

        assert_eq!(codes(&result), [], "{edits}");
        let after = state(&store);
        assert_eq!(after.cells, expected, "{edits}");
        let table = after.tables.as_deref().unwrap();
        for part in ["\"name\":\"Table1\"", &format!("\"area\":\"{area}\"")] {
            assert!(table.contains(part), "{edits}: {table}");
        }

        let redo = store.make_undo(&made.unwrap().changes.undo).unwrap().undo;
        assert_eq!(state(&store), before, "undo of {edits}");
        store.make_undo(&redo).unwrap();
        assert_eq!(state(&store), after, "redo of {edits}");
    }
}

#[test]
fn a_new_table_leaves_defined_names_alone() {
    let mut store = store_with(r#"[["Item"],[1]]"#);
    let named = r#"{"id":"n1","name":"table1","target":{"formula":"=B4"}}"#;
    put(&mut store, &[("name", named)]);

    let taken = create("Data!A1:A2", r#""hasHeaderRow":true,"name":"TABLE1""#);
    let refused = codes(&check(&mut store, &taken));
    assert_eq!(refused.first().unwrap().0, ProblemCode::NameTaken);

    let unnamed = create("Data!A1:A2", r#""hasHeaderRow":true"#);
    assert_eq!(codes(&apply(&mut store, &unnamed).0), []);
    let table = state(&store).tables.unwrap();
    assert!(table.contains("\"name\":\"Table2\""), "{table}");
}

#[test]
fn merged_cells_come_apart_in_a_new_table() {
    let mut store = store_with(r#"[["Item",null],[1,2],[3,null]]"#);
    put(
        &mut store,
        &[
            ("merge", r#"{"id":"m1","area":"A1:B1"}"#),
            ("merge", r#"{"id":"m2","area":"A3:B3"}"#),
        ],
    );
    let before = state(&store);

    let edits = create("Data!A1:B3", r#""hasHeaderRow":true,"name":"Sales""#);
    let (result, made) = apply(&mut store, &edits);

    assert_eq!(codes(&result), []);
    let after = state(&store);
    assert_eq!(after.cells[0], "'Item|'Column1|");
    assert!(after.tables.unwrap().contains("\"name\":\"Sales\""));
    assert_eq!(after.merges.as_deref().unwrap_or("[]"), "[]");
    store.make_undo(&made.unwrap().changes.undo).unwrap();
    assert_eq!(state(&store), before);
}

#[test]
fn cells_that_cant_be_a_table_stay_as_they_are() {
    let mut store = store_with(r#"[["Item","Units"],[1,2],[3,4]]"#);
    let first = create("Data!A1:B3", r#""hasHeaderRow":true,"name":"Sales""#);
    assert_eq!(codes(&apply(&mut store, &first).0), []);

    let header = r#""hasHeaderRow":true"#;
    for (edits, code) in [
        (create("Data!B2:D5", header), ProblemCode::InvalidEdit),
        (create("Data!A6:A7,C6:C7", header), ProblemCode::InvalidEdit),
        (
            create("Data!A6:B8", &format!(r#"{header},"name":"sales""#)),
            ProblemCode::NameTaken,
        ),
        (
            create("Data!A6:B8", &format!(r#"{header},"name":"My table""#)),
            ProblemCode::InvalidEdit,
        ),
        (
            create("Data!A6:B8", &format!(r#"{header},"name":"AB12""#)),
            ProblemCode::InvalidEdit,
        ),
    ] {
        let result = check(&mut store, &edits);
        let found: Vec<_> = codes(&result).into_iter().map(|(code, _)| code).collect();
        assert_eq!(found, [code], "{edits}");
    }
}
