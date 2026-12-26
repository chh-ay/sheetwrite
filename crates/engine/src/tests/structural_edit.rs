//! Row and column inserts that the store cannot hold, and growth past the
//! dense limit into local pages.

use crate::convert::usize_from_u32;
use crate::formula::SHEET_COLS;
use crate::formula::SHEET_ROWS;
use crate::sheet::cells::PagedShape;
use crate::store::CellStore;
use crate::tests::support::write_number_column;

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
    assert!(!store
        .add_rows(empty, 0, usize_from_u32(SHEET_ROWS))
        .is_some());
    assert_eq!(store.row_count(empty), ROWS + 1);
}

/// The dense cells of the two sheets of [`sheet_with_reference`].
const BOTH_SHEETS: usize = 2 * COLS * ROWS;

#[test]
fn dense_growth_past_the_dense_limit_continues_in_local_pages() {
    let (mut store, sheet, reader) = sheet_with_reference();
    store.set_dense_cells_max(BOTH_SHEETS);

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
fn a_sheet_without_room_among_the_dense_ones_gets_pages() {
    const ROOM: usize = 100;
    const WIDTH: usize = 10;
    let mut store = CellStore::new();
    store.set_dense_cells_max(ROOM);

    let dense = store.add_sheet(WIDTH, ROOM.div_euclid(WIDTH));
    assert!(!store.is_local_paged(dense), "it takes exactly the room");
    let local = store.add_sheet(WIDTH, 1);
    assert!(store.is_local_paged(local));

    assert!(store.add_rows(dense, 0, 1).is_some());
    assert!(store.is_local_paged(dense), "it has outgrown the room");
    let next = store.add_sheet(WIDTH, ROOM.div_euclid(WIDTH));
    assert!(!store.is_local_paged(next), "the room is free again");
}

#[test]
fn a_sheet_that_fills_up_moves_to_dense_cells_after_the_edit() {
    const PAGE_ROWS: usize = 4_096;
    const WIDTH: usize = 8;
    const CELLS: usize = PAGE_ROWS * WIDTH;
    let mut store = CellStore::new();
    store.set_dense_cells_max(0);
    let sheet = store.add_sheet(WIDTH, PAGE_ROWS);
    store.set_formula(sheet, 0, 0, "=SUM(B1:C4096)", 0);

    store.set_dense_cells_max(CELLS);
    store.commit_sources();
    assert!(store.is_local_paged(sheet), "one page of eight holds cells");

    store.set_dense_cells_max(CELLS - 1);
    store.begin_mutation();
    for column in [1, 2] {
        write_number_column(&mut store, sheet, column, 0, &[1.0; PAGE_ROWS]);
    }
    store.commit_sources();
    assert!(store.is_local_paged(sheet), "there is no room for it");

    store.set_dense_cells_max(CELLS);
    store.begin_mutation();
    store.set_number(sheet, 5, 1, 3.0, 0);
    assert!(store.is_local_paged(sheet), "the edit is still running");
    store.commit_sources();

    assert!(!store.is_local_paged(sheet));
    assert_eq!(store.get_cell(sheet, 5, 1).num(), 3.0);
    assert_eq!(store.get_cell(sheet, 0, 0).num(), 8_194.0);
    assert_eq!(
        store.formula_source(sheet, 0, 0).as_deref(),
        Some("=SUM(B1:C4096)")
    );
}

#[test]
fn empty_cells_refuse_no_sheet() {
    const SHEETS: u32 = 200;
    const ROWS: usize = 200_000;
    const LAST: usize = 19;
    let mut store = CellStore::new();

    for sheet in 0..SHEETS {
        assert_eq!(store.add_sheet(LAST + 1, ROWS), sheet);
        store.set_number(sheet, 0, 0, 1.0, 0);
        store.set_number(sheet, ROWS - 1, LAST, f64::from(sheet), 0);
    }

    let stored = 2 * usize_from_u32(SHEETS);
    assert_eq!(store.stored_cells(), stored);
    assert!(store.stored_cells_at_most() >= stored);

    for sheet in 0..SHEETS {
        let last = store.get_cell(sheet, ROWS - 1, LAST).num();
        assert_eq!(last, f64::from(sheet));
    }
}

#[test]
fn a_sheet_with_more_places_than_an_index_counts_is_refused() {
    let columns = usize_from_u32(SHEET_COLS);
    let most_rows = usize_from_u32(u32::MAX).div_euclid(columns);
    let mut store = CellStore::new();

    assert!(store.try_add_sheet(columns, most_rows + 1).is_err());
    let sheet = store.add_sheet(columns, most_rows);
    store.set_number(sheet, most_rows - 1, columns - 1, 7.0, 0);

    assert!(store.add_rows(sheet, 0, 1).is_none());
    assert_eq!(store.row_count(sheet), most_rows);
    assert_eq!(store.get_cell(sheet, most_rows - 1, columns - 1).num(), 7.0);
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

    assert!(store.resize_rows(sheet, 14) && store.resize_columns(sheet, 5));
    assert_eq!(texts(&store), written, "after growing");
    assert!(store.resize_rows(sheet, ROWS) && store.resize_columns(sheet, COLS));
    assert_eq!(texts(&store), written, "after shrinking back");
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
