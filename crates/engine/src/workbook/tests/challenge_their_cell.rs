//! Throwaway: my edit takes a table off a cell, somebody else writes there, I undo. Their value
//! has to stay, or the result has to name it.

use sheetwrite_document::{EditOptions, UndoOptions};

use super::{at, block, cells, make, workbook_of, Content};
use crate::store::CellStore;

fn shown(store: &CellStore) -> Vec<String> {
    (0..4)
        .map(|row| {
            let texts: Vec<String> = (0..5)
                .map(|column| {
                    let cell = store.get_cell(0, row, column);
                    cell.string().map_or_else(|| if cell.kind() == 0 { "-".to_owned() } else { cell.num().to_string() }, |text| text.to_string())
                })
                .collect();
            texts.join(" ")
        })
        .collect()
}

fn start() -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(14, 12);
    store.set_sheet_name(sheet, "s1", "Data");
    for (column, name) in ["Item", "Units", "Price"].iter().enumerate() {
        store.set_string(0, 0, column, name, 0);
        for row in 1..4 {
            store.set_number(0, row, column, (row * 10 + column) as f64, 0);
        }
    }
    store.commit_sources();
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A1:C4","columns":[{"id":"c0","name":"Item"},{"id":"c1","name":"Units"},{"id":"c2","name":"Price"}]}}]"#;
    let answer = store.change_objects(table);
    assert!(!answer.contains("\"code\""), "{answer}");
    store
}

#[test]
fn challenge_their_cell() {
    let _ = (at, EditOptions::default());
    let edits = [
        ("resized away", r#"{"action":"resizeTable","name":"Sales","target":"Data!C1:G6"}"#),
        ("resized narrower", r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:A4"}"#),
        ("made cells", r#"{"action":"tableToCells","name":"Sales"}"#),
        ("header off", r#"{"action":"setTableRows","name":"Sales","header":false}"#),
        ("cut away", r#"{"action":"moveCells","source":"Data!A1:C4","startCell":"Data!F6"}"#),
    ];
    for (name, edit) in edits {
        for (row, column) in [(0, 1), (0, 2), (1, 1)] {
            for (kind, content) in [("number", Content::Number(1007.0)), ("text", Content::Text("theirs"))] {
                let mut workbook = workbook_of(start());
                make(&mut workbook, edit);
                let change = cells((row, column), block(1, 1, &[content], None));
                if workbook.make_confirmed(vec![change]).is_err() {
                    println!("## {name}, {kind} at {row},{column}: theirs is refused");
                    continue;
                }
                let between = shown(workbook.store());
                let result = workbook.undo(&UndoOptions::default());
                let after = shown(workbook.store());
                let is_there = after.iter().any(|line| line.contains("1007") || line.contains("theirs"));
                let says = result.problems.iter().next().is_some();
                let word = if is_there { "kept" } else if says { "named" } else { "LOST" };
                println!("## {word} {name}, {kind} at {row},{column}: {between:?} -> {after:?} {:?} {:?}", result.status, result.problems);
                println!("   {} {:?}", sheet_table(workbook.store()), result);
            }
        }
    }
}

fn sheet_table(store: &CellStore) -> String {
    store.sheet_objects(0, "table").unwrap_or_default()
}
