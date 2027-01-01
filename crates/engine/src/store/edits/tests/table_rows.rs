//! What Excel 16.0 (build 20625) does when a table's header or totals row is shown or hidden.

use sheetwrite_document::ProblemCode;

use super::{apply, check, codes, put, store, write};
use crate::store::CellStore;
use crate::tests::support::{formula_text, string};

/// Data!A1:B3 with a cell below, a cell beside the row after it, and a sum in D1.
fn store_with_table() -> CellStore {
    let mut store = store();
    for (target, values) in [
        ("Data!A1:B3", r#"[["Item","Units"],["pen",2],["pad",3]]"#),
        ("Data!B5", r#"[["below"]]"#),
        ("Data!C4", r#"[["beside"]]"#),
    ] {
        assert_eq!(codes(&apply(&mut store, &write(target, values)).0), []);
    }
    put(
        &mut store,
        &[(
            "table",
            r#"{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"}]}"#,
        )],
    );
    let formula = write("Data!D1", r#"[[{"formula":"=SUM(Sales[Units])"}]]"#);
    assert_eq!(codes(&apply(&mut store, &formula).0), []);
    store
}

fn set_rows(rows: &str) -> String {
    format!(r#"[{{"action":"setTableRows","name":"sales",{rows}}}]"#)
}

/// The texts and formulas of the first seven rows, a line for each.
fn cells(store: &CellStore) -> [String; 7] {
    std::array::from_fn(|row| {
        let texts = [0, 1, 2].map(|column| {
            let formula = formula_text(store, 0, row, column);
            if formula.is_empty() {
                string(store, 0, row, column).unwrap_or_default()
            } else {
                formula
            }
        });
        texts.join("|")
    })
}

#[test]
fn the_first_total_waits_for_the_cells_of_its_column() {
    let mut unloaded = CellStore::new();
    let sheet = unloaded.new_paged_sheet(8, 12, 0, 1 << 20, 0).unwrap();
    unloaded.set_sheet_name(sheet, "s1", "Data");
    let table = r#"{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"}]}"#;
    put(&mut unloaded, &[("table", table)]);

    let result = check(&mut unloaded, &set_rows(r#""totals":true"#));

    let first_number = [(ProblemCode::NotLoaded, "Data!B2".to_owned())];
    assert_eq!(codes(&result), first_number);
}

#[derive(Debug, PartialEq)]
struct State {
    cells: [String; 7],
    table: Option<String>,
    sum: String,
}

fn state(store: &CellStore) -> State {
    State {
        cells: cells(store),
        table: store.sheet_objects(0, "table"),
        sum: formula_text(store, 0, 0, 3),
    }
}

/// Makes the edit, and undoes and redoes it.
fn make(store: &mut CellStore, edits: &str) {
    let before = state(store);

    let (result, made) = apply(store, edits);

    assert_eq!(codes(&result), [], "{edits}");
    let after = state(store);
    let redo = store.make_undo(&made.unwrap().changes.undo).unwrap().undo;
    assert_eq!(state(store), before, "undo of {edits}");
    store.make_undo(&redo).unwrap();
    assert_eq!(state(store), after, "redo of {edits}");
}

#[test]
fn the_rows_of_a_table_come_and_go_with_what_they_showed() {
    let plain = [
        "Item|Units|",
        "pen||",
        "pad||",
        "||beside",
        "|below|",
        "||",
        "||",
    ];
    let subtotal = "|=SUBTOTAL(109,Sales[Units])|";
    let with_totals = [
        "Item|Units|",
        "pen||",
        "pad||",
        &format!("Total{subtotal}beside"),
        "||",
        "|below|",
        "||",
    ];
    let own_label = [
        "Item|Units|",
        "pen||",
        "pad||",
        &format!("All{subtotal}beside"),
        "||",
        "|below|",
        "||",
    ];
    let without_header = ["||", "pen||", "pad||", "||beside", "|below|", "||", "||"];
    let header_moved = [
        "note||",
        "Item|Units|",
        "pen||",
        "pad||beside",
        "||",
        "|below|",
        "||",
    ];

    let mut store = store_with_table();
    for (edits, area, expected) in [
        (set_rows(r#""totals":true"#), "A1:B4", with_totals),
        (write("Data!A4", r#"[["All"]]"#), "A1:B4", own_label),
        (set_rows(r#""totals":false"#), "A1:B3", plain),
        (set_rows(r#""totals":true"#), "A1:B4", own_label),
        (set_rows(r#""totals":false"#), "A1:B3", plain),
        (set_rows(r#""header":false"#), "A2:B3", without_header),
        (set_rows(r#""header":true"#), "A1:B3", plain),
        (
            set_rows(r#""header":false,"totals":false"#),
            "A2:B3",
            without_header,
        ),
        (
            write("Data!A1", r#"[["note"]]"#),
            "A2:B3",
            [
                "note||", "pen||", "pad||", "||beside", "|below|", "||", "||",
            ],
        ),
        (set_rows(r#""header":true"#), "A2:B4", header_moved),
    ] {
        make(&mut store, &edits);

        assert_eq!(cells(&store), expected, "{edits}");
        let table = store.sheet_objects(0, "table").unwrap();
        assert!(table.contains(&format!("\"{area}\"")), "{edits}: {table}");
        assert_eq!(formula_text(&store, 0, 0, 3), "=SUM(Sales[Units])");
    }
}

#[test]
fn a_totals_row_comes_back_as_it_was_also_when_it_was_cleared() {
    let subtotal = r#"{"formula":"=SUBTOTAL(109,Sales[Units])"}"#;
    for (row, expected) in [
        (
            format!("[[7,{subtotal}]]"),
            "7|=SUBTOTAL(109,Sales[Units])|beside",
        ),
        ("[[true,null]]".to_owned(), "TRUE||beside"),
        ("[[null,null]]".to_owned(), "||beside"),
    ] {
        let mut store = store_with_table();
        for edits in [
            set_rows(r#""totals":true"#),
            write("Data!A4:B4", &row),
            set_rows(r#""totals":false"#),
            set_rows(r#""totals":true"#),
        ] {
            make(&mut store, &edits);
        }

        assert_eq!(cells(&store)[3], expected, "{row}");
    }
}

/// Recorded in Excel. The formula goes on to read the same cells, also when they move while
/// the row is hidden, and a cell of the row itself is gone.
#[test]
fn a_formula_in_a_hidden_totals_row_follows_its_cells() {
    let push_below = r#"[{"action":"insertCells","target":"Data!A5:B5","shift":"down"}]"#;
    let new_row = r#"[{"action":"insertCells","target":"Data!3:3"}]"#;
    for (cell, typed, between, expected) in [
        ("B4", "=B6", None, "=B6"),
        ("B4", "=$B$6", None, "=$B$6"),
        ("B4", "=SUM(B2:B3)", None, "=SUM(B2:B3)"),
        ("B4", "=B2", None, "=B2"),
        ("B4", "=C4", None, "=C4"),
        ("B4", "=A4/2", None, "=#REF!/2"),
        ("A4", "=SUM(B4:B6)", None, "=SUM(B5:B6)"),
        ("B4", "=B6", Some(push_below), "=B7"),
        ("B4", "=$B$6", Some(push_below), "=$B$7"),
        ("B4", "=SUM(B2:B3)", Some(push_below), "=SUM(B2:B3)"),
        ("B4", "=A4/2", Some(push_below), "=#REF!/2"),
        ("B4", "=SUM(B2:B3)", Some(new_row), "=SUM(B2:B4)"),
        ("B4", "=A4/2", Some(new_row), "=#REF!/2"),
    ] {
        let mut store = store_with_table();
        make(&mut store, &set_rows(r#""totals":true"#));
        let formula = format!(r#"[[{{"formula":"{typed}"}}]]"#);
        make(&mut store, &write(&format!("Data!{cell}"), &formula));

        make(&mut store, &set_rows(r#""totals":false"#));
        if let Some(edits) = between {
            make(&mut store, edits);
        }
        make(&mut store, &set_rows(r#""totals":true"#));

        let (_, table) = store.bindings.tables.with_id("t1").unwrap();
        let totals = crate::convert::usize_from_u32(table.row_end);
        let column = usize::from(cell == "B4");
        let again = formula_text(&store, 0, totals, column);
        assert_eq!(again, expected, "{typed}, {between:?}");
    }
}

#[test]
fn the_first_total_is_a_sum_only_for_a_column_of_numbers() {
    let as_dates = r#"[{"action":"setCellStyle","target":"Data!B2:B3","style":{"numberFormat":{"code":"m/d/yyyy"}}}]"#;
    for (edits, function) in [
        (write("Data!B2:B3", "[[2],[4]]"), 109),
        (write("Data!B2:B3", r#"[["a"],["b"]]"#), 103),
        (write("Data!B2:B3", r#"[[2],["b"]]"#), 103),
        (write("Data!B2:B3", r#"[["a"],[3]]"#), 103),
        (write("Data!B2:B3", "[[null],[null]]"), 103),
        (as_dates.to_owned(), 103),
    ] {
        let mut store = store_with_table();
        assert_eq!(codes(&apply(&mut store, &edits).0), [], "{edits}");

        make(&mut store, &set_rows(r#""totals":true"#));

        let expected = format!("=SUBTOTAL({function},Sales[Units])");
        assert_eq!(formula_text(&store, 0, 3, 1), expected, "{edits}");
    }
}

#[test]
fn a_header_row_is_not_taken_from_the_table_above() {
    let mut store = store();
    let values = r#"[["Name","Count"],[null,null],["pen",2],["pad",3]]"#;
    assert_eq!(
        codes(&apply(&mut store, &write("Data!A1:B4", values)).0),
        []
    );
    let above = r#"{"id":"t2","name":"Above","area":"A1:B2","columns":[{"id":"c","name":"Name"},{"id":"d","name":"Count"}]}"#;
    let headless = r#"{"id":"t1","name":"Sales","area":"A3:B4","hideHeader":true,"columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"}]}"#;
    put(&mut store, &[("table", above), ("table", headless)]);

    make(&mut store, &set_rows(r#""header":true"#));

    let pushed_down = [
        "Name|Count|",
        "||",
        "Item|Units|",
        "pen||",
        "pad||",
        "||",
        "||",
    ];
    assert_eq!(cells(&store), pushed_down);
}

#[test]
fn a_header_stays_while_its_filter_hides_rows() {
    let mut store = store_with_table();
    let filtered = r#"{"id":"t1","name":"Sales","area":"A1:B3","filter":{"columns":[{"columnId":"b","condition":{"top":{"count":1}}}]},"columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"}]}"#;
    put(&mut store, &[("table", filtered)]);

    let refused = check(&mut store, &set_rows(r#""header":false"#));

    let header = (ProblemCode::InvalidEdit, "Data!A1:B1".to_owned());
    assert_eq!(codes(&refused), [header]);
}

#[test]
fn rows_that_cant_change_are_named() {
    let mut store = store_with_table();
    for (edits, expected) in [
        (
            set_rows(r#""header":true,"totals":false"#),
            (ProblemCode::NoChange, "Data!A1:B3"),
        ),
        (
            set_rows(r#""totals":true"#).replace("sales", "Orders"),
            (ProblemCode::ObjectNotFound, ""),
        ),
    ] {
        let (code, place) = expected;
        let result = check(&mut store, &edits);
        assert_eq!(codes(&result), [(code, place.to_owned())], "{edits}");
    }

    make(&mut store, &set_rows(r#""totals":true"#));
    make(
        &mut store,
        &write("Data!A4", r##"[[{"error":"#DIV/0!"}]]"##),
    );
    let refused = check(&mut store, &set_rows(r#""totals":false"#));
    let expected = (ProblemCode::InvalidEdit, "Data!A4".to_owned());
    assert_eq!(codes(&refused), [expected]);
}
