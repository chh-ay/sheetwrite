//! Throwaway: a table's column is deleted and comes back by an undo. Does its formula come back?

use sheetwrite_document::UndoOptions;

use super::{make, workbook_of};
use crate::store::CellStore;

#[test]
fn challenge_deleted_column_comes_back() {
    for count in 2..=6_usize {
        for deleted in 0..count {
            let mut store = CellStore::new();
            for (id, name) in [("s1", "Data"), ("s2", "Other")] {
                let sheet = store.add_sheet(12, 12);
                store.set_sheet_name(sheet, id, name);
            }
            let mut columns = Vec::new();
            for column in 0..count {
                store.set_string(0, 0, column, &format!("H{column}"), 0);
                store.set_number(0, 1, column, 1.0 + column as f64, 0);
                store.set_number(0, 2, column, 10.0, 0);
                columns.push(format!(r#"{{"id":"c{column}","name":"H{column}"}}"#));
            }
            store.commit_sources();
            let last = char::from(b'A' + count as u8 - 1);
            let table = format!(r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t1","name":"Sales","area":"A1:{last}3","columns":[{}]}}}}]"#, columns.join(","));
            let answer = store.change_objects(&table);
            assert!(!answer.contains("\"code\""), "{answer}");
            store.set_formula(1, 0, 0, &format!("=SUM(Sales[H{deleted}])"), 0);
            store.set_formula(1, 1, 0, &format!("=SUM(Data!{0}2:{0}3)", char::from(b'A' + deleted as u8)), 0);
            store.commit_sources();
            let shown = |store: &CellStore| [0, 1].map(|row| (store.formula_source(1, row, 0).unwrap_or_default(), store.get_cell(1, row, 0).num()));
            let before = shown(&store);

            let mut workbook = workbook_of(store);
            let letter = char::from(b'A' + deleted as u8);
            make(&mut workbook, &format!(r#"{{"action":"deleteCells","target":"Data!{letter}:{letter}"}}"#));
            workbook.undo(&UndoOptions::default());
            let after = shown(workbook.store());
            println!("## {} {count} columns, {letter} deleted: {after:?}", if after == before { "right" } else { "WRONG" });
        }
    }
}
