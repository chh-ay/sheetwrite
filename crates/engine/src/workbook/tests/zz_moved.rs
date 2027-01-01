//! Probe of a reader: I delete, somebody else cuts the rest away, I undo and redo. No table.
use sheetwrite_base::{Area, Cut};

use super::*;
use crate::tests::support::shown as value;

fn begin() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(9, 30);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    write(&mut workbook, "Data!B4:B7", "[[2],[3],[5],[7]]");
    write(&mut workbook, "Data!H1:H2", r#"[[{"formula":"=SUM(B4:B7)"}],[{"formula":"=B5*10"}]]"#);
    workbook
}

fn change(workbook: &mut Workbook, edit: &str) -> EditResult {
    workbook.edit(edits_from_json(&format!("[{edit}]")).unwrap(), &EditOptions::default())
}

/// B4:B6 to B20, by somebody else.
fn their_cut() -> Vec<Change> {
    let sheet = SheetId::new("s1").unwrap();
    let cut = Cut::new(Area::new(at(3, 1), at(5, 1)), at(19, 1)).unwrap();
    vec![Change::Move(MoveChange::Shift { sheet, shift: Shift::Cut(cut) })]
}

fn told(workbook: &Workbook) -> String {
    let store = workbook.store();
    let mut all = Vec::new();
    for row in 0..30 {
        for column in 0..9 {
            let formula = formula_text(store, 0, row, column);
            if !formula.is_empty() { all.push(format!("{formula} -> {}", value(store, 0, row, column))); }
        }
    }
    all.join("  ;  ")
}

#[test]
fn zz_moved_without_a_table() {
    for (mine, theirs) in [
        (r#"{"action":"deleteCells","target":"Data!7:7"}"#, r#"{"action":"moveCells","source":"Data!B4:B6","startCell":"Data!B20"}"#),
        (r#"{"action":"deleteCells","target":"Data!4:4"}"#, r#"{"action":"moveCells","source":"Data!B4:B6","startCell":"Data!B20"}"#),
        (r#"{"action":"deleteCells","target":"Data!5:5"}"#, r#"{"action":"moveCells","source":"Data!B4:B6","startCell":"Data!B20"}"#),
        (r#"{"action":"deleteCells","target":"Data!B7","shift":"up"}"#, r#"{"action":"moveCells","source":"Data!B4:B6","startCell":"Data!B20"}"#),
    ] {
        let mut alone = begin();
        let of_alone = if mine.contains("7") { theirs.to_owned() } else { theirs.replace("B4:B6", "B5:B7") };
        change(&mut alone, &of_alone);
        let mut own = begin();
        change(&mut own, mine);
        own.make_confirmed(their_cut()).unwrap();
        println!("PLAIN {mine} | {theirs}\n    only they {}\n    both      {}", told(&alone), told(&own));
        for turn in 1..3 {
            let undone = own.undo(&UndoOptions::default());
            println!("    undo {turn} {:?} {:?} {}", undone.status, codes(&undone), told(&own));
            let redone = own.redo(&UndoOptions::default());
            println!("    redo {turn} {:?} {:?} {}", redone.status, codes(&redone), told(&own));
        }
    }
}
