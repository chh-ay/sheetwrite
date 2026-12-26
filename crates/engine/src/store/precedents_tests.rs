use sheetwrite_base::{Area, CellPos, Col, Row};

use crate::store::CellStore;

fn at(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).expect("a row of the sheet"),
        col: Col::new(column).expect("a column of the sheet"),
    }
}

fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(at(first.0, first.1), at(last.0, last.1))
}

/// `Data` and `Summary` with 20 rows and 6 columns.
fn store() -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let data = store.add_sheet(6, 20);
    let summary = store.add_sheet(6, 20);
    store.set_sheet_name(data, "data", "Data");
    store.set_sheet_name(summary, "summary", "Summary");
    (store, data, summary)
}

#[test]
fn precedents_are_the_cells_a_formula_names_on_any_sheet() {
    let (mut store, data, summary) = store();
    assert!(store.set_named_range("Rate", -1, data, 1, 1, 1, 1));
    store.set_formula(summary, 0, 0, "=SUM(Data!A1:A9)*Rate+B7+SUM(Data!C:C)", 0);
    store.set_number(data, 0, 0, 1.0, 0);

    let reads = store.precedents(summary, at(0, 0));
    for expected in [
        (data, area((1, 1), (1, 1))),
        (summary, area((6, 1), (6, 1))),
        (data, area((0, 0), (8, 0))),
        (data, area((0, 2), (1_048_575, 2))),
    ] {
        assert!(reads.contains(&expected), "{expected:?} in {reads:?}");
    }
    assert_eq!(reads.len(), 4);

    assert!(
        store.precedents(data, at(0, 0)).is_empty(),
        "a value reads nothing"
    );
    assert!(store.precedents(99, at(0, 0)).is_empty(), "no such sheet");
}

#[test]
fn dependents_are_the_direct_readers_and_follow_edits() {
    let (mut store, data, summary) = store();
    store.set_formula(data, 5, 2, "=A1+1", 0);
    store.set_formula(summary, 3, 0, "=SUM(Data!A1:B4)", 0);
    store.set_formula(summary, 0, 3, "=Data!A1", 0);
    // Reads A1 only through another formula.
    store.set_formula(data, 6, 2, "=C6*2", 0);

    assert_eq!(
        store.dependents(data, at(0, 0)),
        [(data, at(5, 2)), (summary, at(0, 3)), (summary, at(3, 0))]
    );
    assert_eq!(store.dependents(data, at(3, 1)), [(summary, at(3, 0))]);

    assert!(store.add_rows(data, 0, 2).is_some());
    store.set_number(summary, 0, 3, 7.0, 0);
    assert!(store.dependents(data, at(0, 0)).is_empty());
    assert_eq!(
        store.dependents(data, at(2, 0)),
        [(data, at(7, 2)), (summary, at(3, 0))]
    );
    assert!(store.dependents(99, at(0, 0)).is_empty());
}

#[test]
fn all_dependents_are_found_through_formulas_and_filled_cells() {
    let (mut store, data, summary) = store();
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
