use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use crate::store::CellStore;

fn at(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).expect("a row of the sheet"),
        col: Col::new(column).expect("a column of the sheet"),
    }
}

#[test]
fn all_dependents_are_found_through_formulas_and_filled_cells() {
    let mut store = CellStore::new();
    let data = store.add_sheet(6, 20);
    let summary = store.add_sheet(6, 20);
    store.set_sheet_name(data, "data", "Data");
    store.set_sheet_name(summary, "summary", "Summary");
    store.set_number(data, 0, 0, 1.0, 0);
    store.set_formula(data, 0, 1, "=A1*{1;2;3}", 0);
    store.set_formula(summary, 0, 0, "=Data!B3+1", 0);
    store.set_formula(summary, 1, 0, "=SUM(A1:A1)", 0);
    store.set_formula(summary, 2, 0, "=1+1", 0);
    store.commit_sources();

    let mut found = store.all_dependents(&[(data, at(0, 0))]);
    found.sort_unstable();
    assert_eq!(
        found,
        [(data, at(0, 1)), (summary, at(0, 0)), (summary, at(1, 0))]
    );
    assert!(store.all_dependents(&[(summary, at(1, 0))]).is_empty());
}
