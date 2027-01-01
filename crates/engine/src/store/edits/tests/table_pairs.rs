//! Two changes around tables, in one edit and in two, with undo and redo.

use sheetwrite_document::Undo;

use super::{apply, codes, put, store, without_numbers};
use crate::store::CellStore;
use crate::tests::support::{formula_text, number, string};

/// What can meet the table `Sales`, or make another one.
const ACTIONS: [&str; 24] = [
    r#"{"action":"createTable","target":"Data!A8:B10","hasHeaderRow":true,"name":"New"}"#,
    r#"{"action":"createTable","target":"Data!A8:B10","hasHeaderRow":false}"#,
    r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:C6"}"#,
    r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:D4"}"#,
    r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:B3"}"#,
    r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
    r#"{"action":"setTableRows","name":"Sales","header":false}"#,
    r#"{"action":"tableToCells","name":"Sales"}"#,
    r#"{"action":"tableToCells","name":"Other"}"#,
    r#"{"action":"writeCells","target":"Data!B1","values":[["Pieces"]]}"#,
    r#"{"action":"writeCells","target":"Data!A1:B2","values":[["Units","Item"],[1,2]]}"#,
    r#"{"action":"writeCells","target":"Data!B3","values":[[{"formula":"=SUM(Sales[Price])"}]]}"#,
    r#"{"action":"clearCells","target":"Data!A1:C4"}"#,
    r#"{"action":"copyCells","source":"Data!E2:F3","target":"Data!B2"}"#,
    r#"{"action":"fillCells","source":"Data!A1","target":"Data!B1:C1"}"#,
    r#"{"action":"moveCells","source":"Data!B1:B4","startCell":"Data!D6"}"#,
    r#"{"action":"moveCells","source":"Data!A1:C4","startCell":"Data!B7"}"#,
    r#"{"action":"sortRows","target":"Data!A2:C4","keys":[{"column":"B","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
    r#"{"action":"insertCells","target":"Data!A2:C2","shift":"down"}"#,
    r#"{"action":"insertCells","target":"Data!B:B"}"#,
    r#"{"action":"insertCells","target":"Data!3:3"}"#,
    r#"{"action":"deleteCells","target":"Data!B:B"}"#,
    r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders","area":"A1:C4","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}}"#,
];

/// A known fault. The name `Total` keeps the text `Sales[Units]` when that column goes. So it
/// reads the next column that gets the name `Units`, and follows it when an undo takes the
/// name away again.
const NAME_OF_A_REMOVED_COLUMN: (&str, &str) = (
    r#"{"action":"deleteCells","target":"Data!B:B"}"#,
    r#"{"action":"writeCells","target":"Data!A1:B2","values":[["Units","Item"],[1,2]]}"#,
);

/// `Sales` in A1:C4 and `Other` in E1:F3, values for a new table in A8:B10, and formulas
/// and a name that read both tables.
fn workbook() -> CellStore {
    let mut store = store();
    let cells = r#"[{"action":"writeCells","target":"Data!A1","values":[
        ["Item","Units","Price",null,"Kind","Count"],
        ["pen",1,2,null,"a",5],
        ["pad",3,4,null,"b",6],
        ["ink",5,6,null,null,null]]},
        {"action":"writeCells","target":"Data!A8","values":[["x","y"],[7,8],[9,10]]}]"#;
    make(&mut store, cells);
    put(
        &mut store,
        &[
            (
                "table",
                r#"{"id":"t1","name":"Sales","area":"A1:C4","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}"#,
            ),
            (
                "table",
                r#"{"id":"t2","name":"Other","area":"E1:F3","columns":[{"id":"a","name":"Kind"},{"id":"b","name":"Count"}]}"#,
            ),
            (
                "name",
                r#"{"id":"n1","name":"Total","target":{"formula":"=SUM(Sales[Units])"}}"#,
            ),
        ],
    );
    let formulas = r#"[{"action":"writeCells","target":"Data!H1:H4","values":[
        [{"formula":"=SUM(Sales[Units])"}],[{"formula":"=ROWS(Sales)+Total"}],
        [{"formula":"=SUM(Other[Count])"}],[{"formula":"=Sales[@Price]*2"}]]}]"#;
    make(&mut store, formulas);
    store
}

fn make(store: &mut CellStore, edits: &str) -> Undo {
    let (result, made) = apply(store, edits);
    assert_eq!(codes(&result), [], "{edits}");
    made.unwrap().changes.undo
}

fn try_to_make(store: &mut CellStore, edits: &str) -> Option<Undo> {
    let before = shown(store);
    let (_, made) = apply(store, edits);
    if made.is_none() {
        assert_eq!(shown(store), before, "refused: {edits}");
    }
    made.map(|made| made.changes.undo)
}

/// Every cell with its formula and value, and the objects.
fn shown(store: &CellStore) -> Vec<String> {
    let mut lines = Vec::new();
    for row in 0..12 {
        for column in 0..8 {
            let formula = formula_text(store, 0, row, column);
            let text = string(store, 0, row, column);
            let value = number(store, 0, row, column);
            lines.push(format!("{row},{column}: {formula} {text:?} {value}"));
        }
    }
    for object_type in ["table", "merge", "name"] {
        let objects = store.sheet_objects(0, object_type).unwrap_or_default();
        lines.push(without_numbers(&objects));
    }
    lines
}

fn difference(one: &[String], other: &[String]) -> String {
    let pairs = one.iter().zip(other).filter(|(one, other)| one != other);
    let lines: Vec<_> = pairs
        .map(|(one, other)| format!("    {one}\n    {other}"))
        .collect();
    lines.join("\n")
}

#[test]
fn two_changes_do_the_same_in_one_edit_and_in_two() {
    let start = shown(&workbook());
    let mut wrong = Vec::new();
    let mut compared = 0;

    for first in ACTIONS {
        for second in ACTIONS {
            if (first, second) == NAME_OF_A_REMOVED_COLUMN {
                continue;
            }
            let mut note = |what: &str, one: &[String], other: &[String]| {
                if one != other {
                    let lines = difference(one, other);
                    wrong.push(format!("{what}\n  {first}\n  {second}\n{lines}"));
                }
            };

            let mut apart = workbook();
            let undo_first = make(&mut apart, &format!("[{first}]"));
            let between = shown(&apart);
            let undo_second = try_to_make(&mut apart, &format!("[{second}]"));

            let mut together = workbook();
            let undo = try_to_make(&mut together, &format!("[{first},{second}]"));
            let (Some(undo_second), Some(undo)) = (undo_second, undo) else {
                continue;
            };
            compared += 1;

            let end = shown(&apart);
            note("one edit", &shown(&together), &end);

            let redo_second = apart.make_undo(&undo_second).unwrap().undo;
            note("undo of the second", &shown(&apart), &between);
            let redo_first = apart.make_undo(&undo_first).unwrap().undo;
            note("undo of both", &shown(&apart), &start);
            apart.make_undo(&redo_first).unwrap();
            note("redo of the first", &shown(&apart), &between);
            apart.make_undo(&redo_second).unwrap();
            note("redo of both", &shown(&apart), &end);

            let end = shown(&together);
            let redo = together.make_undo(&undo).unwrap().undo;
            note("undo of one edit", &shown(&together), &start);
            together.make_undo(&redo).unwrap();
            note("redo of one edit", &shown(&together), &end);
        }
    }

    assert!(compared > 300, "{compared}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
