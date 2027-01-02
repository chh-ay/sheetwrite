//! Clears of so many cells that they are marked as changed in runs, not one by one.

use super::{apply, clear};
use crate::store::CellStore;

const ROWS: usize = 1_300;

/// Numbers in B and C, without those of B in each `gap`th row. A1 wants to spill over B1.
fn filled(gap: usize) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, ROWS);
    store.set_sheet_name(sheet, "s1", "Data");
    for row in 0..ROWS {
        if row % gap != gap - 1 {
            store.set_number(sheet, row, 1, 1.0, 0);
        }
        store.set_number(sheet, row, 2, 2.0, 0);
    }
    for (row, column, source) in [
        (0, 0, "=SEQUENCE(1,2)"),
        (0, 3, "=SUM(B:C)"),
        (1, 3, "=B901*10"),
        (2, 3, "=COUNT(B2:B1300)"),
    ] {
        store.set_formula(sheet, row, column, source, 0);
    }
    store.commit_sources();
    store
}

fn shown(store: &CellStore) -> Vec<Option<String>> {
    let places = [(0, 0), (0, 1), (0, 3), (1, 3), (2, 3), (ROWS - 1, 2)];
    places
        .map(|(row, column)| store.get_cell(0, row, column).string())
        .into()
}

fn numbers(store: &CellStore) -> [f64; 5] {
    [(0, 1), (0, 3), (1, 3), (2, 3), (ROWS - 1, 2)]
        .map(|(row, column)| store.get_cell(0, row, column).num())
}

#[test]
fn whole_columns_with_and_without_gaps_are_cleared_and_come_back() {
    // One gap makes three runs. A gap in each third row makes too many.
    for gap in [700, 3] {
        let mut store = filled(gap);
        let (texts, before) = (shown(&store), numbers(&store));
        assert_eq!(texts[0].as_deref(), Some("#SPILL!"), "B1 is filled");

        let (_, made) = apply(&mut store, &clear("Data!B:C"));

        // The spill has room now, and its second cell is all that B and C show.
        assert_eq!(numbers(&store), [2.0, 2.0, 0.0, 0.0, 0.0], "gap {gap}");
        assert_eq!(shown(&store)[0], None, "gap {gap}");

        let undone = store.make_undo(&made.unwrap().changes.undo).unwrap();
        assert_eq!((shown(&store), numbers(&store)), (texts, before));

        store.make_undo(&undone.undo).unwrap();
        assert_eq!(numbers(&store), [2.0, 2.0, 0.0, 0.0, 0.0], "gap {gap}");
    }
}

/// Each column begins in the row below the last one of the column before, so only the column tells
/// where a run ends.
#[test]
fn columns_like_stairs_are_cleared_and_come_back() {
    const STEP: usize = 700;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(5, 2 * STEP);
    store.set_sheet_name(sheet, "s1", "Data");
    for row in 0..2 * STEP {
        store.set_number(sheet, row, row.div_euclid(STEP), 1.0, 0);
    }
    for (row, source) in ["=SUM(A:A)", "=SUM(B:B)", "=B701*5"].iter().enumerate() {
        store.set_formula(sheet, row, 4, source, 0);
    }
    store.commit_sources();
    let sums = |store: &CellStore| [0, 1, 2].map(|row| store.get_cell(0, row, 4).num());
    assert_eq!(sums(&store), [700.0, 700.0, 5.0]);

    let (_, made) = apply(&mut store, &clear("Data!A:B"));
    assert_eq!(sums(&store), [0.0; 3], "cleared");

    store.make_undo(&made.unwrap().changes.undo).unwrap();
    assert_eq!(sums(&store), [700.0, 700.0, 5.0], "undone");
}
