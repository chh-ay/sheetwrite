//! Row and column inserts that the store cannot hold, and growth past the
//! dense limit into local pages.

use crate::calc::{SHEET_COLS, SHEET_ROWS};
use crate::cells::{PagedShape, MAX_DENSE_CELLS, MAX_LOCAL_PAGED_CELLS};
use crate::store::CellStore;

const COLS: usize = 2;
const ROWS: usize = 4;

/// A count whose cell total overflows `usize` on every target.
const OVERFLOWING_ROWS: usize = usize::MAX.div_euclid(COLS) + 1;

fn sheet_with_reference() -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLS, ROWS);
    let reader = store.add_sheet(COLS, ROWS);
    store.set_sheet_name(sheet, "grid", "Grid");
    store.set_sheet_name(reader, "reader", "Reader");
    store.set_number(sheet, 1, 0, 7.0, 0);
    store.set_formula(sheet, 0, 1, "=A2", 0);
    store.set_formula(reader, 0, 0, "=Grid!A2", 0);
    store.recompute(sheet);
    (store, sheet, reader)
}

fn assert_unchanged(store: &CellStore, sheet: u32, reader: u32) {
    assert_eq!(store.row_count(sheet), ROWS, "the row count");
    assert_eq!(
        store.formula_source(sheet, 0, 1).as_deref(),
        Some("=A2"),
        "the same-sheet reference"
    );
    assert_eq!(
        store.formula_source(reader, 0, 0).as_deref(),
        Some("=Grid!A2"),
        "the cross-sheet reference"
    );
    assert_eq!(
        store.get_cell(sheet, 1, 0).num(),
        7.0,
        "the referenced value"
    );
}

#[test]
fn a_row_insert_whose_cell_count_overflows_changes_nothing() {
    let (mut store, sheet, reader) = sheet_with_reference();

    assert!(!store.add_rows(sheet, 0, OVERFLOWING_ROWS).is_some());
    assert_unchanged(&store, sheet, reader);
}

#[test]
fn a_sheet_without_columns_has_a_row_limit_too() {
    let mut store = CellStore::new();
    let empty = store.add_sheet(0, ROWS);
    let reader = store.add_sheet(COLS, ROWS);
    store.set_sheet_name(empty, "grid", "Grid");
    store.set_formula(reader, 0, 0, "=Grid!A1048576", 0);

    assert!(store.add_rows(empty, 0, 1).is_some());
    assert!(!store.add_rows(empty, 0, MAX_LOCAL_PAGED_CELLS).is_some());
    assert_eq!(store.row_count(empty), ROWS + 1);
}

/// The dense cells of the two sheets of [`sheet_with_reference`].
const BOTH_SHEETS: usize = 2 * COLS * ROWS;

#[test]
fn dense_growth_past_the_dense_limit_continues_in_local_pages() {
    let (mut store, sheet, reader) = sheet_with_reference();
    store.set_storage_limits(BOTH_SHEETS, MAX_LOCAL_PAGED_CELLS);

    assert!(store.add_rows(sheet, 0, 1).is_some());
    store.recompute(sheet);
    assert!(store.is_local_paged(sheet));
    assert!(
        !store.is_local_paged(reader),
        "only the sheet that grows moves"
    );
    assert!(!store.is_paged(sheet), "a local sheet loads no pages");
    assert_eq!(store.get_cell(sheet, 2, 0).num(), 7.0);
    assert_eq!(
        store.formula_source(reader, 0, 0).as_deref(),
        Some("=Grid!A3")
    );
    assert_eq!(store.get_cell(reader, 0, 0).num(), 7.0);

    // Inserted columns move a dense sheet to local pages too.
    let wide = store.add_sheet(1, ROWS);
    assert!(store.insert_cols(wide, 0, COLS).is_some());
    assert!(store.is_local_paged(wide));
    assert_eq!(store.col_count(wide), COLS + 1);
}

#[test]
fn local_growth_past_the_local_limit_changes_nothing() {
    let (mut store, sheet, reader) = sheet_with_reference();
    store.set_storage_limits(BOTH_SHEETS, BOTH_SHEETS);

    assert!(!store.add_rows(sheet, 0, ROWS + 1).is_some());
    assert_unchanged(&store, sheet, reader);

    assert!(
        store.add_rows(sheet, 0, ROWS).is_some(),
        "exactly at the local limit"
    );
    assert!(
        !store.add_rows(sheet, 0, 1).is_some(),
        "one row past the local limit"
    );
    assert_eq!(store.row_count(sheet), 2 * ROWS);
}

#[test]
fn host_storage_limits_place_sheets_and_refuse_growth() {
    const DENSE_LIMIT: usize = 100;
    const LOCAL_LIMIT: usize = 300;
    const WIDTH: usize = 10;
    let mut store = CellStore::new();
    store.set_storage_limits(DENSE_LIMIT, LOCAL_LIMIT);

    let dense = store.add_sheet(WIDTH, DENSE_LIMIT.div_euclid(WIDTH));
    assert!(!store.is_local_paged(dense), "exactly at the dense limit");
    let local = store.add_sheet(WIDTH, DENSE_LIMIT.div_euclid(WIDTH));
    assert!(store.is_local_paged(local), "past the dense limit");
    assert!(
        store.try_add_sheet(WIDTH, 21).is_err(),
        "210 more local cells pass the local limit"
    );

    assert!(store.add_rows(dense, 0, 1).is_some());
    assert!(
        store.is_local_paged(dense),
        "growing past the dense limit moves the sheet to local pages"
    );
    assert!(
        !store.add_rows(dense, 0, WIDTH + 1).is_some(),
        "310 local cells pass the local limit"
    );
    assert_eq!(store.row_count(dense), DENSE_LIMIT.div_euclid(WIDTH) + 1);
}

#[test]
fn host_storage_limits_above_the_engine_ceilings_are_capped() {
    let mut store = CellStore::new();
    store.set_storage_limits(usize::MAX, usize::MAX);

    let columns = 20;
    let local = store.add_sheet(columns, MAX_DENSE_CELLS.div_euclid(columns) + 1);
    assert!(
        store.is_local_paged(local),
        "past the engine's dense ceiling"
    );
    assert!(store
        .try_add_sheet(
            columns,
            (MAX_LOCAL_PAGED_CELLS - MAX_DENSE_CELLS).div_euclid(columns)
        )
        .is_err());
}

#[test]
fn a_paged_sheet_rejects_a_chunk_size_it_cannot_round() {
    let mut store = CellStore::new();
    let oversized_chunk_rows = usize::MAX.div_euclid(2) + 2;
    assert!(store
        .try_add_paged_sheet(PagedShape {
            n_cols: 1,
            row_count: ROWS,
            chunk_rows: oversized_chunk_rows,
            byte_budget: 0,
            max_dirty_cells: 0,
        })
        .is_err());
    assert!(store.sheets.is_empty());
}

#[test]
fn a_resize_at_the_end_keeps_every_reference() {
    let (mut store, sheet, reader) = sheet_with_reference();
    let formulas = ["=COUNTBLANK(A1:A100)", "=A50", "=SUM(A1:F1)", "=SUM(A:A)"];
    for (row, formula) in formulas.iter().enumerate() {
        store.set_formula(
            reader,
            row,
            1,
            &formula.replace('A', "Grid!A").replace(":Grid!A", ":A"),
            0,
        );
        store.set_formula(sheet, row, 1, formula, 0);
    }
    store.recompute(sheet);
    let texts = |store: &CellStore| -> Vec<Option<String>> {
        [sheet, reader]
            .into_iter()
            .flat_map(|owner| (0..ROWS).map(move |row| (owner, row)))
            .map(|(owner, row)| store.formula_source(owner, row, 1))
            .collect()
    };
    let written = texts(&store);

    type Resize = fn(&mut CellStore, u32, usize) -> bool;
    let resizes: [(Resize, usize, usize); 2] = [
        (CellStore::resize_rows, 14, ROWS),
        (CellStore::resize_columns, 5, COLS),
    ];
    for (resize, length, original) in resizes {
        assert!(resize(&mut store, sheet, length));
        assert_eq!(texts(&store), written, "after growing");
        assert!(resize(&mut store, sheet, original));
        assert_eq!(texts(&store), written, "after shrinking back");
    }
    assert_eq!(
        (store.row_count(sheet), store.row_count(reader)),
        (ROWS, ROWS)
    );
}

#[test]
fn a_shrink_cuts_names_and_refuses_rows_that_hold_cells() {
    let (mut store, sheet, reader) = sheet_with_reference();
    store.set_number(sheet, 3, 0, 5.0, 0);
    store.set_formula(sheet, 3, 1, "=A4*2", 0);
    store.set_formula(reader, 1, 0, "=Grid!A4+Grid!B4", 0);
    assert!(store.set_named_range("Last", -1, sheet, 3, 0, 3, 1));
    assert!(store.set_named_range("Whole", -1, sheet, 0, 0, 3, 1));
    store.set_formula(reader, 2, 0, "=ROWS(Whole)", 0);
    store.set_formula(reader, 3, 0, "=SUM(Last)", 0);
    store.commit_sources();

    assert!(!store.resize_rows(sheet, 3), "a number and a formula");
    store.clear_cell(sheet, 3, 0, 0);
    assert!(!store.resize_rows(sheet, 3), "a formula");
    store.clear_cell(sheet, 3, 1, 0);
    store.begin_mutation();
    assert!(store.resize_rows(sheet, 3));
    store.commit_sources();

    assert_eq!(store.get_cell(reader, 1, 0).num(), 0.0);
    assert_eq!(
        store.formula_source(reader, 1, 0).as_deref(),
        Some("=Grid!A4+Grid!B4")
    );
    assert_eq!(store.get_cell(reader, 2, 0).num(), 3.0);
    assert_eq!(
        store.get_cell(reader, 3, 0).string().as_deref(),
        Some("#REF!")
    );

    store.begin_mutation();
    assert!(store.resize_rows(sheet, 4));
    store.commit_sources();
    assert_eq!(store.formula_source(sheet, 3, 1), None);
    assert_eq!(store.get_cell(reader, 1, 0).num(), 0.0);
}

#[test]
fn a_sheet_is_never_larger_than_excels() {
    let (rows, columns) = (SHEET_ROWS as usize, SHEET_COLS as usize);
    let paged = |n_cols, row_count| PagedShape {
        n_cols,
        row_count,
        chunk_rows: 0,
        byte_budget: 0,
        max_dirty_cells: 0,
    };
    let mut store = CellStore::new();
    // Without columns no cell counts toward the other limits.
    assert!(store.try_add_sheet(0, rows + 1).is_err());
    assert!(store.try_add_sheet(columns + 1, 1).is_err());
    assert!(store.try_add_paged_sheet(paged(1, rows + 1)).is_err());
    assert!(store.try_add_paged_sheet(paged(columns + 1, 1)).is_err());

    for tallest in [
        store.try_add_sheet(0, rows).unwrap(),
        store.try_add_paged_sheet(paged(1, rows)).unwrap(),
    ] {
        assert!(store.add_rows(tallest.raw(), 0, 1).is_none());
        assert_eq!(store.row_count(tallest.raw()), rows);
    }
    let widest = store.try_add_sheet(columns, 1).unwrap();
    assert!(store.insert_cols(widest.raw(), 0, 1).is_none());
    assert_eq!(store.col_count(widest.raw()), columns);
}
