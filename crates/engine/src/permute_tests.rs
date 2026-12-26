//! In-place row sort in the engine: cells move with their row, formulas
//! follow Excel's sort rules and spill ranges move only as a whole.

use crate::permute::PERMUTE_PARTIAL_SPILL;
use crate::store::{CellStore, BLOCK_INVALID, BLOCK_OK};
use crate::tests::support::{shown, write_number_column};
use sheetwrite_document::MadeBy;

const ROWS: usize = 6;
const COLS: usize = 4;
const STYLE: u32 = 7;

fn sheet() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLS, ROWS);
    store.set_sheet_name(sheet, "sheet1", "Sheet1");
    (store, sheet)
}

fn losses(store: &CellStore, sheet: u32, columns: usize, order: &[u32]) -> Vec<u32> {
    store.permute_rows_losses(sheet, 0, 0, columns, order)
}

fn column(store: &CellStore, sheet: u32, column: usize, rows: usize) -> Vec<String> {
    (0..rows)
        .map(|row| shown(store, sheet, row, column))
        .collect()
}

#[test]
fn values_and_styles_move_with_their_row_and_other_columns_stay() {
    let (mut store, sheet) = sheet();
    for (row, value) in [30.0, 10.0, 20.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    store.set_string(sheet, 0, 1, "c", STYLE);
    store.set_string(sheet, 1, 1, "a", 0);
    store.set_bool(sheet, 2, 1, true, 0);
    store.set_string(sheet, 0, 2, "first", 0);
    store.set_string(sheet, 1, 2, "second", 0);

    assert_eq!(
        store.permute_rows(sheet, 0, 0, 2, &[1, 2, 0], false),
        BLOCK_OK
    );
    store.recompute(sheet);

    assert_eq!(column(&store, sheet, 0, 3), ["10", "20", "30"]);
    assert_eq!(column(&store, sheet, 1, 3), ["a", "TRUE", "c"]);
    assert_eq!(store.get_cell(sheet, 2, 1).style(), STYLE);
    assert_eq!(column(&store, sheet, 2, 2), ["first", "second"]);
}

#[test]
fn an_order_that_is_not_a_permutation_changes_nothing() {
    let (mut store, sheet) = sheet();
    store.set_number(sheet, 0, 0, 2.0, 0);
    store.set_number(sheet, 1, 0, 1.0, 0);

    assert_eq!(
        store.permute_rows(sheet, 0, 0, 1, &[1, 1], false),
        BLOCK_INVALID
    );
    assert_eq!(
        store.permute_rows(sheet, 0, 0, 1, &[0, 2], false),
        BLOCK_INVALID
    );
    assert_eq!(
        store.permute_rows(sheet, ROWS - 1, 0, 1, &[1, 0], false),
        BLOCK_INVALID
    );
    assert_eq!(
        store.permute_rows(sheet, 0, COLS, 1, &[1, 0], false),
        BLOCK_INVALID
    );

    assert_eq!(column(&store, sheet, 0, 2), ["2", "1"]);
}

/// Microsoft Support, "Dynamic array formulas and spilled array behavior":
/// only the anchor of a spill holds its formula, so a sort cannot move part
/// of the spill, nor a spill cell whose anchor is outside the rectangle.
#[test]
fn a_spill_over_several_rows_rejects_the_sort() {
    let (mut store, sheet) = sheet();
    store.set_formula(sheet, 0, 0, "=SEQUENCE(3)", 0);
    store.set_formula(sheet, 4, 2, "=SEQUENCE(1,2)", 0);
    store.set_number(sheet, 0, 1, 3.0, 0);
    store.set_number(sheet, 1, 1, 1.0, 0);
    store.set_number(sheet, 2, 1, 2.0, 0);
    store.recompute(sheet);

    assert_eq!(
        store.permute_rows(sheet, 0, 0, 2, &[1, 2, 0], false),
        PERMUTE_PARTIAL_SPILL
    );
    assert_eq!(column(&store, sheet, 1, 3), ["3", "1", "2"]);
    assert_eq!(
        store.permute_rows(sheet, 4, 3, 1, &[1, 0], false),
        PERMUTE_PARTIAL_SPILL
    );
}

#[test]
fn sorting_back_takes_apart_a_spill_that_the_sort_let_through() {
    let (mut store, sheet) = sheet();
    store.set_formula(sheet, 1, 0, "=SEQUENCE(3)", 0);
    store.set_number(sheet, 2, 0, 9.0, 0);
    store.set_formula(sheet, 0, 3, "=SUM(A2:A5)", 0);
    store.recompute(sheet);
    let blocked = column(&store, sheet, 0, 5);
    let total = shown(&store, sheet, 0, 3);

    // The value in the way goes below the array, which fills its range then.
    let sorted = store.permute_rows(sheet, 2, 0, 1, &[1, 2, 0], false);
    assert_eq!(sorted, BLOCK_OK);
    store.recompute(sheet);
    assert_eq!(column(&store, sheet, 0, 5), ["", "1", "2", "3", "9"]);

    assert_eq!(
        store.permute_rows(sheet, 2, 0, 1, &[2, 0, 1], false),
        PERMUTE_PARTIAL_SPILL
    );
    let undone = store.permute_rows(sheet, 2, 0, 1, &[2, 0, 1], true);
    assert_eq!(undone, BLOCK_OK);
    store.recompute(sheet);
    assert_eq!(column(&store, sheet, 0, 5), blocked);
    assert_eq!(shown(&store, sheet, 0, 3), total);
}

#[test]
fn a_spill_inside_one_row_moves_with_its_anchor() {
    let (mut store, sheet) = sheet();
    store.set_formula(sheet, 0, 0, "=SEQUENCE(1,2,5)", 0);
    store.set_number(sheet, 1, 0, 1.0, 0);
    store.recompute(sheet);

    assert_eq!(store.permute_rows(sheet, 0, 0, 2, &[1, 0], false), BLOCK_OK);
    store.recompute(sheet);

    assert_eq!(column(&store, sheet, 0, 2), ["1", "5"]);
    assert_eq!(column(&store, sheet, 1, 2), ["", "6"]);
}

#[test]
fn losses_name_the_formulas_that_the_inverse_cannot_restore() {
    let (mut store, sheet) = sheet();
    store.set_formula(sheet, 1, 0, "=A1", 0);
    store.set_formula(sheet, 2, 0, "=B3", 0);

    assert_eq!(losses(&store, sheet, 2, &[1, 2, 0]), [2]);
    assert!(losses(&store, sheet, 2, &[0, 0, 1]).is_empty());
}

#[test]
fn row_order_targets_invert_the_order_and_reject_other_lists() {
    let (store, _) = sheet();

    assert_eq!(store.row_order_targets(&[2, 0, 1]), [1, 2, 0]);
    assert_eq!(store.row_order_targets(&[0]), [0]);
    assert!(store.row_order_targets(&[0, 0]).is_empty());
    assert!(store.row_order_targets(&[1, 2]).is_empty());
}

#[test]
fn the_current_region_is_bounded_by_empty_rows_and_columns() {
    let (mut store, sheet) = sheet();
    store.set_number(sheet, 1, 1, 1.0, 0);
    store.set_number(sheet, 2, 1, 2.0, 0);
    store.set_number(sheet, 3, 2, 3.0, 0);
    store.set_number(sheet, 5, 0, 9.0, 0);

    assert_eq!(store.current_region(sheet, 1, 1), [1, 1, 3, 2]);
    assert_eq!(store.current_region(sheet, 5, 0), [5, 0, 5, 0]);
    assert!(store.current_region(sheet, ROWS, 0).is_empty());
}

fn paged_beside_plain() -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let paged = store.add_paged_sheet(2, ROWS, 2, 0, 100);
    let plain = store.add_sheet(2, ROWS);
    store.begin_page_load();
    write_number_column(&mut store, paged, 0, 0, &[1.0, 2.0, 3.0]);
    store.commit_sources();
    (store, paged, plain)
}

fn print_outcome(story: &str, call: impl FnOnce() -> String) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(call));
    let outcome = result.unwrap_or_else(|_| "STOPPED".to_owned());
    println!("PROBE {story}: {outcome}");
}

#[test]
fn probe_calls_that_the_store_checks() {
    println!("PROBE debug assertions: {}", cfg!(debug_assertions));
    print_outcome("unread cells cut to a paged sheet by somebody else", || {
        let (mut store, paged, _) = paged_beside_plain();
        store.begin_peer_edit();
        let status = store.move_cells(paged, 2, 0, 2, 1, paged, 0, 1, false);
        store.commit_sources();
        format!("status {status}, state {}", store.cell_state(paged, 1, 1))
    });
    print_outcome("unread cells cut to a plain sheet by somebody else", || {
        let (mut store, paged, plain) = paged_beside_plain();
        store.begin_peer_edit();
        let status = store.move_cells(paged, 2, 0, 2, 1, plain, 0, 0, false);
        store.commit_sources();
        format!("status {status}, state {}", store.cell_state(plain, 1, 0))
    });
    print_outcome("an edit inside another", || {
        let (mut store, ..) = paged_beside_plain();
        store.begin_history_step();
        format!("revision {}", store.begin_history_step())
    });
    print_outcome("a load inside an edit, then the next edit", || {
        let (mut store, ..) = paged_beside_plain();
        store.begin_history_step();
        store.begin_page_load();
        store.commit_sources();
        store.commit_sources();
        format!("revision {}", store.begin_history_step())
    });
    print_outcome("a load inside somebody else's edit, then a rollback", || {
        let (mut store, ..) = paged_beside_plain();
        store.begin_peer_edit();
        store.begin_page_load();
        store.commit_sources();
        store.commit_sources();
        store.begin_rollback();
        store.commit_sources();
        "goes on".to_owned()
    });
    print_outcome("unloading the last cell", || {
        let (mut store, paged, _) = paged_beside_plain();
        store.unload_range(paged, 0, 0, ROWS - 1, 1);
        "goes on".to_owned()
    });
    print_outcome("unloading past the end", || {
        let (mut store, paged, _) = paged_beside_plain();
        store.unload_range(paged, 0, 0, ROWS, 1);
        "goes on".to_owned()
    });
}
/// `?` is a cell no page has brought.
fn half_read(edit: impl FnOnce(&mut CellStore, u32) -> u32) -> Vec<String> {
    const UNREAD: u8 = 0;
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(2, ROWS, 2, 0, 100);
    store.begin_page_load();
    write_number_column(&mut store, sheet, 0, 0, &[1.0, 2.0, 3.0]);
    write_number_column(&mut store, sheet, 1, 0, &[10.0, 20.0]);
    store.set_formula(sheet, 2, 1, "=A3*10", 0);
    store.commit_sources();
    store.recompute(sheet);

    store.begin_peer_edit();
    assert_eq!(edit(&mut store, sheet), BLOCK_OK);
    store.commit_sources();
    store.recompute(sheet);

    (0..ROWS)
        .map(|row| {
            let cells = [0, 1].map(|column| {
                if store.cell_state(sheet, row, column) == UNREAD {
                    "?".to_owned()
                } else {
                    shown(&store, sheet, row, column)
                }
            });
            cells.join(" ")
        })
        .collect()
}

#[test]
fn a_cell_no_page_brought_stays_unread_when_another_client_moves_it() {
    assert_eq!(
        half_read(|store, sheet| store.permute_rows(sheet, 0, 0, 2, &[5, 2, 4, 0, 3, 1], false)),
        ["? ?", "3 30", "? ?", "1 10", "? ?", "2 20"]
    );
    assert_eq!(
        half_read(|store, sheet| store.move_rows(sheet, 0, 1, 4, MadeBy::ThisPerson)),
        ["2 20", "3 30", "? ?", "? ?", "1 10", "? ?"]
    );
    assert_eq!(
        half_read(|store, sheet| store.move_cols(sheet, 0, 1, 1, MadeBy::ThisPerson)),
        ["10 1", "20 2", "30 3", "? ?", "? ?", "? ?"]
    );
    assert_eq!(
        half_read(|store, sheet| store.move_cells(sheet, 2, 0, 2, 1, sheet, 0, 0, false)),
        ["3 10", "? 20", " 30", " ?", "? ?", "? ?"]
    );
}
