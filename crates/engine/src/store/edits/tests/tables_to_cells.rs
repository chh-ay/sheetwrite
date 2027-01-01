//! What Excel 16.0 (build 20625) writes in formulas when a table becomes plain cells.

use super::{apply, check, codes, put, store, write};
use crate::store::CellStore;
use crate::tests::support::{formula_text, number};
use sheetwrite_document::ProblemCode;

const TABLE: &str = r#"{"id":"t1","name":"Sales","area":"A1:C3","columns":[
    {"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Double"}]}"#;
const TO_CELLS: &str = r#"[{"action":"tableToCells","name":"sales"}]"#;

/// The row and column of a formula, the formula, and what Excel makes of it.
type Converted = ((usize, usize), &'static str, &'static str);

const FORMULAS: [Converted; 5] = [
    ((0, 4), "=SUM(Sales[Units])", "=SUM(Data!$B$2:$B$3)"),
    ((1, 4), "=ROWS(Sales)", "=ROWS(Data!$A$2:$C$3)"),
    (
        (2, 4),
        "=COUNTA(Sales[[#Headers],[Item]:[Units]])",
        "=COUNTA(Data!$A$1:$B$1)",
    ),
    ((1, 2), "=[@Units]*2", "=Data!$B2*2"),
    ((2, 2), "=[@Units]*2", "=Data!$B3*2"),
];

fn make(store: &mut CellStore, edits: &str) -> sheetwrite_document::Undo {
    let (result, made) = apply(store, edits);
    assert_eq!(codes(&result), [], "{edits}");
    made.unwrap().changes.undo
}

fn write_formula(store: &mut CellStore, (row, column): (usize, usize), formula: &str) {
    let letter = ["A", "B", "C", "D", "E"][column];
    let target = format!("Data!{letter}{}", row + 1);
    make(
        store,
        &write(&target, &format!(r#"[[{{"formula":"{formula}"}}]]"#)),
    );
}

fn texts(store: &CellStore) -> [String; 5] {
    FORMULAS.map(|((row, column), ..)| formula_text(store, 0, row, column))
}

#[test]
fn formulas_read_the_same_cells_without_the_table() {
    let mut store = store();
    let values = r#"[["Item","Units","Double"],["a",1,null],["b",2,null]]"#;
    make(&mut store, &write("Data!A1", values));
    let total = r#"{"id":"n1","name":"Total","target":{"formula":"=SUM(sales[units])+1"}}"#;
    put(&mut store, &[("table", TABLE), ("name", total)]);
    for (cell, formula, _) in FORMULAS {
        write_formula(&mut store, cell, formula);
    }
    let shown = |store: &CellStore| (texts(store), store.sheet_objects(0, "name"));
    let before = shown(&store);

    let undo = make(&mut store, TO_CELLS);

    let after = shown(&store);
    assert_eq!(after.0, FORMULAS.map(|(_, _, plain)| plain.to_owned()));
    let name = after.1.as_deref().unwrap();
    assert!(name.contains("=SUM(Data!$B$2:$B$3)+1"), "{name}");
    assert_eq!(number(&store, 0, 0, 4), 3.0);
    let gone = codes(&check(&mut store, TO_CELLS));
    assert_eq!(gone.first().unwrap().0, ProblemCode::ObjectNotFound);

    let redo = store.make_undo(&undo).unwrap().undo;
    assert_eq!(shown(&store), before);
    store.make_undo(&redo).unwrap();
    assert_eq!(shown(&store), after);
}

/// Also from another sheet, where no row is the one of the table.
#[test]
fn a_reference_to_its_row_comes_back_as_it_was_written() {
    for formula in [
        "=Sales[@[Units]]*2",
        "=Sales[@Units]*2",
        "=COUNTA(Sales[@[Item]:[Units]])",
    ] {
        for sheet in [0, 1] {
            let mut store = store();
            let other = store.add_sheet(5, 5);
            store.set_sheet_name(other, "other", "Other");
            put(&mut store, &[("table", TABLE)]);
            store.set_formula(sheet, 1, 4, formula, 0);
            store.recompute(sheet);

            let undo = make(&mut store, TO_CELLS);
            store.make_undo(&undo).unwrap();

            assert_eq!(formula_text(&store, sheet, 1, 4), formula, "on {sheet}");
        }
    }
}

#[test]
fn a_table_whose_filter_hides_rows_stays_a_table() {
    let mut store = store();
    let filtered = TABLE.replace(
        r#""columns":["#,
        r#""filter":{"columns":[{"columnId":"b","condition":{"top":{"count":1}}}]},"columns":["#,
    );
    put(&mut store, &[("table", &filtered)]);

    let refused = codes(&check(&mut store, TO_CELLS));

    let expected = (ProblemCode::InvalidEdit, "Data!A1:C1".to_owned());
    assert_eq!(refused, [expected]);
}

#[test]
fn a_new_table_that_is_undone_leaves_later_formulas_their_cells() {
    let mut store = store();
    make(&mut store, &write("Data!A1", r#"[["Units"],[1],[2]]"#));
    let create =
        r#"[{"action":"createTable","target":"Data!A1:A3","hasHeaderRow":true,"name":"Sales"}]"#;
    let undo = make(&mut store, create);
    write_formula(&mut store, (0, 4), "=SUM(Sales[Units])");

    store.make_undo(&undo).unwrap();

    assert_eq!(formula_text(&store, 0, 0, 4), "=SUM(Data!$A$2:$A$3)");
    assert_eq!(number(&store, 0, 0, 4), 3.0);
}
