use sheetwrite_base::{Area, Cut};
use sheetwrite_document::{
    apply_edits, edits_from_json, A1Reference, Change, EditOptions, MoveChange, NewIds, SheetId,
};

use super::{apply, open, put, store};
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::confirmed_changes::changes_of;
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;
use crate::tests::support::{formula_text, string};

/// `Sales` in A1:C4 with Item, Units and Price, and formulas that name its columns.
fn sales() -> CellStore {
    let mut store = store();
    for (column, name) in ["Item", "Units", "Price"].into_iter().enumerate() {
        store.set_string(0, 0, column, name, 0);
    }
    for row in 1..4 {
        store.set_number(0, row, 1, 10.0, 0);
        store.set_number(0, row, 2, 2.0, 0);
    }
    put(
        &mut store,
        &[(
            "table",
            r#"{"id":"t","name":"Sales","area":"A1:C4","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}"#,
        )],
    );
    store.set_formula(0, 6, 4, "=SUM(Sales[Units])", 0);
    store.set_formula(0, 7, 4, "=SUM(Sales[Pieces])", 0);
    store.recompute_all_sheets();
    store
}

/// The header cells, which must be texts and the names of the columns.
fn headers(store: &CellStore) -> Vec<String> {
    let shown: Vec<_> = (0..3)
        .map(|column| string(store, 0, 0, column).expect("a header is a text"))
        .collect();
    let (_, table) = store.bindings.tables.with_id("t").unwrap();
    let names: Vec<_> = table.columns.iter().map(|own| own.name.clone()).collect();
    assert_eq!(shown, names);
    shown
}

fn enter(target: &str, text: &str) -> String {
    format!(r#"{{"action":"enterText","target":"{target}","text":"{text}"}}"#)
}

fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"{target}","values":{values}}}"#)
}

#[test]
fn a_header_names_its_column_as_in_excel() {
    let long = "x".repeat(256);
    let cases = [
        (enter("Data!B1", "Pieces"), ["Item", "Pieces", "Price"]),
        (enter("Data!B1", "7"), ["Item", "7", "Price"]),
        (enter("Data!B1", "1/2/2024"), ["Item", "1/2/2024", "Price"]),
        (enter("Data!B1", "50%"), ["Item", "50%", "Price"]),
        (enter("Data!B1", "true"), ["Item", "TRUE", "Price"]),
        (enter("Data!B1", "=1+1"), ["Item", "0", "Price"]),
        (enter("Data!B1", "ITEM"), ["Item", "ITEM2", "Price"]),
        (enter("Data!B1", "UNITS"), ["Item", "UNITS", "Price"]),
        (enter("Data!B1", &long), ["Item", &long[1..], "Price"]),
        (write("Data!B1", "7"), ["Item", "7", "Price"]),
        (write("Data!B1:C1", r#""X""#), ["Item", "X", "X2"]),
        (
            r#"{"action":"clearCells","target":"Data!B1:C1"}"#.to_owned(),
            ["Item", "Column1", "Column2"],
        ),
    ];

    for (edit, expected) in cases {
        let mut store = sales();
        let (result, made) = apply(&mut store, &format!("[{edit}]"));
        assert!(made.is_some(), "{edit}: {result:?}");
        assert_eq!(headers(&store), expected, "{edit}");
        store.recompute_all_sheets();
        assert_eq!(store.get_cell(0, 6, 4).num().to_bits(), 30.0_f64.to_bits());

        let undone = store.make_undo(&made.unwrap().changes.undo).unwrap();
        assert_eq!(headers(&store), ["Item", "Units", "Price"], "{edit}");
        assert_eq!(formula_text(&store, 0, 6, 4), "=SUM(Sales[Units])");

        store.make_undo(&undone.undo).unwrap();
        assert_eq!(headers(&store), expected, "{edit}, again");
    }
}

/// Recorded in Excel: the pasted formula still sums what was called Units.
#[test]
fn formulas_follow_headers_that_trade_their_names() {
    let mut store = sales();
    let edit = write(
        "Data!B1:E1",
        r#"[["Price","Units",null,{"formula":"=SUM(Sales[Units])"}]]"#,
    );
    let (result, made) = apply(&mut store, &format!("[{edit}]"));

    assert!(made.is_some(), "{result:?}");
    assert_eq!(headers(&store), ["Item", "Price", "Units"]);
    assert_eq!(formula_text(&store, 0, 6, 4), "=SUM(Sales[Price])");
    assert_eq!(formula_text(&store, 0, 0, 4), "=SUM(Sales[Price])");
}

/// Recorded in Excel: the table stays, and the numbers in the block become its headers.
#[test]
fn plain_cells_pasted_over_a_whole_table_name_its_columns() {
    let mut store = sales();
    let block = "[[111,112,113],[1,2,3],[4,5,6],[7,8,9]]";
    apply(&mut store, &format!("[{}]", write("Data!A9:C12", block)));
    let paste = r#"[{"action":"copyCells","source":"Data!A9:C12","target":"Data!A1"}]"#;

    let (result, made) = apply(&mut store, paste);

    assert!(made.is_some(), "{result:?}");
    assert_eq!(headers(&store), ["111", "112", "113"]);
    assert_eq!(formula_text(&store, 0, 6, 4), "=SUM(Sales[112])");
    store.recompute_all_sheets();
    assert_eq!(store.get_cell(0, 6, 4).num().to_bits(), 15.0_f64.to_bits());

    store.make_undo(&made.unwrap().changes.undo).unwrap();
    assert_eq!(headers(&store), ["Item", "Units", "Price"]);
    assert_eq!(formula_text(&store, 0, 6, 4), "=SUM(Sales[Units])");
}

/// `Sales[Pieces]` named nothing before the edit, so it must again afterwards.
#[test]
fn an_edit_that_is_taken_back_leaves_every_name_and_result() {
    let edits = [
        enter("Data!B1", "Pieces"),
        write("Data!B1:C1", r#"[["Price","Units"]]"#),
        write("Data!A1:B3", "5"),
    ];
    for edit in edits {
        let mut store = sales();
        let before = whole_store(&store);
        let list = edits_from_json(&format!("[{edit},{}]", write("Missing!A1", "1"))).unwrap();
        let (_, made) = open(&mut store, &NewIds::new(1), |workbook| {
            apply_edits(list, workbook, &EditOptions::default())
        });

        assert!(made.is_none());
        assert_eq!(whole_store(&store), before, "{edit}");
    }
}

#[test]
fn an_undo_gets_a_number_when_the_old_name_is_taken() {
    let mut store = sales();
    let (_, made) = apply(&mut store, &format!("[{}]", enter("Data!B1", "Pieces")));
    let undo = made.unwrap().changes.undo;
    apply(&mut store, &format!("[{}]", enter("Data!C1", "Units")));

    store.make_undo(&undo).unwrap();
    assert_eq!(headers(&store), ["Item", "Units2", "Units"]);
}

/// Recorded in Excel. `Sales` stays in A1:C4, and `=SUM(Sales[Units])` follows its column.
#[test]
fn a_cut_names_the_headers_that_it_empties_or_fills() {
    let cases = [
        // The header and a row of data go beside the table.
        (
            "A1:C2",
            "E1",
            ["Column1", "Column2", "Column3"],
            "=SUM(Sales[Column2])",
        ),
        (
            "B1",
            "E1",
            ["Item", "Column1", "Price"],
            "=SUM(Sales[Column1])",
        ),
        (
            "A1",
            "B1",
            ["Column1", "Item", "Price"],
            "=SUM(Sales[Item])",
        ),
        (
            "E1",
            "B1",
            ["Item", "Column1", "Price"],
            "=SUM(Sales[Column1])",
        ),
    ];

    for (source, target, expected, formula) in cases {
        let mut store = sales();
        let whole = whole_store(&store);
        let sheet = SheetId::new("s1").unwrap();
        let cut = Cut::new(area_named(source), area_named(target).first()).unwrap();
        let change = [Change::Move(MoveChange::cut_between(&sheet, &sheet, cut))];

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        steps.make_confirmed(&change).unwrap();
        steps.take_back();
        assert_eq!(whole_store(&store), whole);

        let undo = store.make_confirmed(&change).unwrap().undo;
        assert_eq!(headers(&store), expected);
        assert_eq!(formula_text(&store, 0, 6, 4), formula);

        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(headers(&store), ["Item", "Units", "Price"]);
        assert_eq!(formula_text(&store, 0, 6, 4), "=SUM(Sales[Units])");

        store.make_undo(&redo).unwrap();
        assert_eq!(headers(&store), expected);
    }
}

fn area_named(text: &str) -> Area {
    let reference = A1Reference::read(text).unwrap();
    reference.areas()[0]
}

/// Somebody typed it before they saw the table over that cell.
#[test]
fn what_others_write_becomes_the_name_as_well() {
    let mut author = store();
    let (_, made) = apply(&mut author, &format!("[{}]", write("Data!B1", "0.5")));
    let back = made.unwrap().changes.undo;
    let sent = author.make_undo(&back).unwrap().undo;

    let mut store = sales();
    store.make_confirmed(&changes_of(&sent)).unwrap();
    assert_eq!(headers(&store), ["Item", "0.5", "Price"]);
}
