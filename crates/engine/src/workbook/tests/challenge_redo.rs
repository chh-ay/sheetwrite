//! Throwaway: somebody else writes one cell between two edits of mine. Two undos and two redos
//! have to bring both edits back.

use sheetwrite_document::{EditResult, UndoOptions};

use super::{block, cells, make, workbook_of, Content};
use crate::store::CellStore;

fn start(rows: usize) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(rows, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    store.set_number(0, 1, 1, 2.0, 0);
    store.commit_sources();
    store
}

fn short(result: &EditResult) -> String {
    let problems: Vec<String> = result.problems.iter().map(|own| format!("{:?}: {}", own.code, own.message)).collect();
    format!("{:?} r{} {problems:?}", result.status, result.local_revision)
}

#[test]
fn challenge_redo() {
    let firsts = [
        ("row at 12", r#"{"action":"insertCells","target":"Data!12:12"}"#),
        ("row at 3", r#"{"action":"insertCells","target":"Data!3:3"}"#),
        ("row away", r#"{"action":"deleteCells","target":"Data!12:12"}"#),
        ("a cell", r#"{"action":"writeCells","target":"Data!H1","values":[[7]]}"#),
    ];
    let seconds = [
        ("table", r#"{"action":"createTable","target":"Data!B6:D7","hasHeaderRow":true}"#),
        ("merge", r#"{"action":"mergeCells","target":"Data!F5:F6"}"#),
        ("another cell", r#"{"action":"writeCells","target":"Data!H2","values":[[8]]}"#),
    ];
    for rows in [10, 14, 30] {
        for (first_name, first) in firsts {
            for (second_name, second) in seconds {
                for has_other in [false, true] {
                    let mut workbook = workbook_of(start(rows));
                    make(&mut workbook, first);
                    if has_other {
                        let theirs = cells((1, 1), block(1, 1, &[Content::Number(1011.0)], None));
                        workbook.make_confirmed(vec![theirs]).unwrap();
                    }
                    make(&mut workbook, second);
                    let options = UndoOptions::default();
                    let steps = [workbook.undo(&options), workbook.undo(&options), workbook.redo(&options), workbook.redo(&options)];
                    let is_right = steps.iter().all(|own| format!("{:?}", own.status) == "Changed");
                    println!("## {} {rows} rows, {first_name}, {second_name}, other {has_other}: {}", if is_right { "right" } else { "WRONG" }, steps.iter().map(short).collect::<Vec<_>>().join(" | "));
                }
            }
        }
    }
}
