//! Throwaway: `Sales[@Item]` outside its table, after lines or cells moved. The same text entered
//! once more has to give the same value.

use super::{make, workbook_of};
use crate::store::CellStore;

fn shown(store: &CellStore, at: (u32, usize, usize)) -> String {
    let cell = store.get_cell(at.0, at.1, at.2);
    format!("{}/{}/{}", cell.kind(), cell.num(), cell.string().unwrap_or_default())
}

fn start(at: (u32, usize, usize), formula: &str) -> CellStore {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(14, 12);
        store.set_sheet_name(sheet, id, name);
    }
    for (row, item) in ["Item", "pen", "pad", "ink", "cap", "box"].iter().enumerate() {
        store.set_string(0, row, 0, item, 0);
        if row == 0 {
            store.set_string(0, 0, 1, "Units", 0);
        } else {
            store.set_number(0, row, 1, row as f64, 0);
        }
    }
    store.commit_sources();
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A1:B6","columns":[{"id":"c0","name":"Item"},{"id":"c1","name":"Units"}]}}]"#;
    let answer = store.change_objects(table);
    assert!(!answer.contains("\"code\""), "{answer}");
    store.set_formula(at.0, at.1, at.2, formula, 0);
    store.commit_sources();
    store
}

#[test]
fn challenge_this_row() {
    let edits = [
        ("row in", r#"{"action":"insertCells","target":"Data!3:3"}"#),
        ("row out", r#"{"action":"deleteCells","target":"Data!3:3"}"#),
        ("cells in", r#"{"action":"insertCells","target":"Data!A3:B3","shift":"down"}"#),
        ("cells out", r#"{"action":"deleteCells","target":"Data!A3:B3","shift":"up"}"#),
        ("sorted", r#"{"action":"sortRows","target":"Data!A2:B6","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":false}]}"#),
        ("table cut", r#"{"action":"moveCells","source":"Data!A1:B6","startCell":"Data!A2"}"#),
    ];
    for formula in ["=Sales[@Item]", "=Sales[@Units]*10"] {
        for (place, at) in [("beside, row 4", (0, 3, 7)), ("other sheet, row 4", (1, 3, 7))] {
            for (name, edit) in edits {
                let mut workbook = workbook_of(start(at, formula));
                let before = shown(workbook.store(), at);
                make(&mut workbook, edit);
                // The formula may have moved with its row.
                let now = (2..6).map(|row| (at.0, row, at.2)).find(|at| workbook.store().formula_source(at.0, at.1, at.2).is_some());
                let Some(now) = now else {
                    println!("## {formula} {place}, {name}: the formula is gone");
                    continue;
                };
                let text = workbook.store().formula_source(now.0, now.1, now.2).unwrap_or_default();
                let kept = shown(workbook.store(), now);
                let store = &mut workbook.store;
                store.set_formula(now.0, now.1, now.2, &text, 0);
                store.commit_sources();
                let again = shown(store, now);
                println!("## {} {formula} {place}, {name}: before {before}, now row {} {text} {kept}, typed again {again}", if kept == again { "right" } else { "WRONG" }, now.1 + 1);
            }
        }
    }
}
