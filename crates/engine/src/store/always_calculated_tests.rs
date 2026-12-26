//! `alwaysCalculatedCells` against workbooks Excel saved: the cells it lists
//! are the ones Excel marks `ca="1"`.

use crate::eval::CELLS_LOOKED_UP;
use crate::store::CellStore;

/// The cells of `sheet` that `alwaysCalculatedCells` lists, as `(row, column)`, sorted.
fn listed(store: &mut CellStore, sheet: u32) -> Vec<(u32, u32)> {
    let packed = store.always_calculated_cells();
    let mut cells: Vec<(u32, u32)> = packed
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|&&[cell_sheet, _, _]| cell_sheet == sheet)
        .map(|&[_, row, column]| (row, column))
        .collect();
    cells.sort_unstable();
    cells
}

/// Volatile and circular formulas and every formula that reads one, on the
/// same sheet or another, are listed; a formula that reads neither is not.
/// Builds the workbook Excel 16.0.20625 saved with `ca="1"` on every formula
/// but A7 of Sheet1 and A2 of Sheet2, and compares the lists.
#[test]
fn volatile_and_circular_formulas_and_their_readers_are_calculated_always() {
    let mut store = CellStore::new();
    let first = store.add_sheet(2, 8);
    let second = store.add_sheet(1, 2);
    assert!(store.set_sheet_name(first, "s1", "Sheet1"));
    assert!(store.set_sheet_name(second, "s2", "Sheet2"));
    for (row, source) in [
        "=A1+1",
        "=A1+5",
        "=RAND()",
        "=A3*2",
        "=A4+1",
        "=SUM(A3:A5)",
        "=B1+1",
    ]
    .into_iter()
    .enumerate()
    {
        store.set_formula(first, row, 0, source, 0);
    }
    store.set_number(first, 0, 1, 3.0, 0);
    store.set_formula(second, 0, 0, "=Sheet1!A4+1", 0);
    store.set_formula(second, 1, 0, "=Sheet1!B1+1", 0);
    store.commit_sources();

    assert_eq!(
        listed(&mut store, first),
        [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]
    );
    assert_eq!(listed(&mut store, second), [(0, 0)]);
}

/// Excel 16.0 saved this workbook with `ca="1"` on every formula but `C4`: also on `C2`, `C3` and
/// `C5`, which read only cells that `A1` fills.
#[test]
fn formulas_that_read_the_filled_cells_of_a_volatile_array_are_calculated_always() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 7);
    store.set_formula(sheet, 0, 0, "=RANDARRAY(3)", 0);
    for (row, source) in [
        "=A1*2",
        "=A2*2",
        "=SUM(A2:A3)",
        "=1+1",
        "=C2+1",
        "=SUM(A1#)",
        "=C1+1",
    ]
    .into_iter()
    .enumerate()
    {
        store.set_formula(sheet, row, 2, source, 0);
    }
    store.commit_sources();

    assert_eq!(
        listed(&mut store, sheet),
        [(0, 0), (0, 2), (1, 2), (2, 2), (4, 2), (5, 2), (6, 2)]
    );
}

/// With 500 other formulas the search goes through the three cells, otherwise through what all
/// formulas read. Both find the same readers, and 20,000 cells aren't looked up one by one.
#[test]
fn readers_of_a_large_array_are_found_without_a_lookup_per_cell() {
    for (rows, others) in [(3, 0), (3, 500), (20_000, 0)] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(6, 20_000);
        store.set_formula(sheet, 0, 0, &format!("=RANDARRAY({rows})"), 0);
        store.set_formula(sheet, 0, 2, "=A2*2", 0);
        store.set_formula(sheet, 1, 2, "=SUM(A2:A3)", 0);
        store.set_formula(sheet, 2, 2, "=SUM(B1:B3)", 0);
        for row in 0..others {
            store.set_formula(sheet, row, 4, &format!("=F{}+1", row + 1), 0);
        }
        store.commit_sources();

        CELLS_LOOKED_UP.with(|count| count.set(0));
        assert_eq!(listed(&mut store, sheet), [(0, 0), (0, 2), (1, 2)]);
        let counted = CELLS_LOOKED_UP.with(std::cell::Cell::get);
        assert!(counted <= 20, "{rows} rows: {counted} lookups");
    }
}

/// A workbook whose formulas are neither volatile nor circular lists
/// nothing. Builds one value and one formula over it.
#[test]
fn a_workbook_without_volatile_or_circular_formulas_lists_nothing() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 2);
    store.set_number(sheet, 0, 0, 1.0, 0);
    store.set_formula(sheet, 1, 0, "=A1*2", 0);
    store.commit_sources();
    assert!(store.always_calculated_cells().is_empty());
}
