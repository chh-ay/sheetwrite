//! Excel's Cut and Paste moves a block of cells, and every reference to
//! the moved cells follows them
//! (<https://support.microsoft.com/en-us/office/move-or-copy-cells-and-cell-contents-803d65eb-6a3e-4534-8c6f-ff12d1c4139e>).

use crate::store::{CellStore, BLOCK_INVALID, BLOCK_OK, BLOCK_RESOURCE_LIMIT};
use crate::tests::support::{formula_text as text, number, string, write_number_column};
use crate::value::types::KIND_EMPTY;

const ROWS: usize = 30;
const COLS: usize = 8;

/// `Data` and `Summary`, both empty.
fn store() -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let data = store.add_sheet(COLS, ROWS);
    let summary = store.add_sheet(COLS, ROWS);
    store.set_sheet_name(data, "data", "Data");
    store.set_sheet_name(summary, "summary", "Summary");
    (store, data, summary)
}

fn is_empty(store: &CellStore, sheet: u32, row: usize, column: usize) -> bool {
    store.get_cell(sheet, row, column).kind() == KIND_EMPTY
}

/// The text of `formula` in `Summary!A1` after the block of `Data` at
/// `from` (`[row, column, rows, columns]`) moves to `to` on `Data`.
fn after_move(formula: &str, from: [usize; 4], to: (usize, usize)) -> String {
    let (mut store, data, summary) = store();
    store.set_formula(summary, 0, 0, formula, 0);
    let [row, column, rows, columns] = from;
    assert_eq!(
        store.move_cells(data, row, column, rows, columns, data, to.0, to.1, false),
        BLOCK_OK,
        "the move succeeds"
    );
    text(&store, summary, 0, 0)
}

#[test]
fn a_range_moves_an_edge_only_when_the_block_holds_it_and_moves_along_it() {
    // The last cell moves down the column: the range follows it.
    assert_eq!(
        after_move("=SUM(Data!A1:A10)", [9, 0, 1, 1], (14, 0)),
        "=SUM(Data!A1:A15)"
    );
    // The first column moves along the row: the range follows it.
    assert_eq!(
        after_move("=SUM(Data!A2:D2)", [1, 0, 1, 1], (1, 1)),
        "=SUM(Data!B2:D2)"
    );
    // The last cell moves to the side: the range stays.
    assert_eq!(
        after_move("=SUM(Data!A1:A10)", [9, 0, 1, 1], (9, 2)),
        "=SUM(Data!A1:A10)"
    );
    // A cell inside the range moves out: the range stays.
    assert_eq!(
        after_move("=SUM(Data!A1:A10)", [4, 0, 1, 1], (19, 0)),
        "=SUM(Data!A1:A10)"
    );
    // The whole range moves with the block.
    assert_eq!(
        after_move("=SUM(Data!A1:B2)", [0, 0, 3, 3], (10, 4)),
        "=SUM(Data!E11:F12)"
    );
    // A whole column keeps spanning its sheet.
    assert_eq!(
        after_move("=SUM(Data!A:A)", [0, 0, 1, 1], (5, 0)),
        "=SUM(Data!A:A)"
    );
    // Only `A:A`, which runs to the sheet edge at row 1,048,576, keeps
    // spanning it; a range down to the last row of a short sheet does not. Its
    // last cell lands inside it, so the range loses only the row it left.
    assert_eq!(
        after_move("=SUM(Data!A1:A30)", [29, 0, 1, 1], (24, 0)),
        "=SUM(Data!A1:A29)"
    );
    // A reference to a cell the block lands on becomes `#REF!`.
    assert_eq!(
        after_move("=Data!C5+SUM(Data!C5:C5)", [0, 0, 1, 1], (4, 2)),
        "=#REF!+SUM(#REF!)"
    );
}

/// Excel 16, with B1:C1 and then B9 cut to another sheet.
#[test]
fn a_range_loses_an_end_that_is_cut_to_another_sheet() {
    let (mut store, data, summary) = store();
    store.set_formula(data, 9, 5, "=SUM(B1:B9)+SUM(A1:C9)", 0);
    store.set_formula(summary, 0, 0, "=SUM(Data!$B$1:$B$9)", 0);

    assert_eq!(
        store.move_cells(data, 0, 1, 1, 2, summary, 5, 5, false),
        BLOCK_OK
    );
    assert_eq!(text(&store, data, 9, 5), "=SUM(B2:B9)+SUM(A1:C9)");
    assert_eq!(text(&store, summary, 0, 0), "=SUM(Data!$B$2:$B$9)");

    assert_eq!(
        store.move_cells(data, 8, 1, 1, 1, summary, 7, 5, false),
        BLOCK_OK
    );
    assert_eq!(text(&store, data, 9, 5), "=SUM(B2:B8)+SUM(A1:C9)");
    assert_eq!(text(&store, summary, 0, 0), "=SUM(Data!$B$2:$B$8)");
}

#[test]
fn a_block_moves_to_another_sheet() {
    let (mut store, data, summary) = store();
    store.set_number(data, 0, 0, 3.0, 0);
    store.set_number(data, 4, 1, 5.0, 0);
    store.set_formula(data, 1, 0, "=A1+B5", 0);
    store.set_formula(summary, 0, 0, "=Data!A2", 0);

    // Data!A1:A2 lands on Summary!C3:C4.
    assert_eq!(
        store.move_cells(data, 0, 0, 2, 1, summary, 2, 2, false),
        BLOCK_OK
    );
    store.recompute(data);
    store.recompute(summary);

    assert!(is_empty(&store, data, 0, 0), "Data!A1 is empty");
    assert_eq!(text(&store, summary, 3, 2), "=C3+Data!B5");
    assert_eq!(number(&store, summary, 3, 2), 8.0);
    // A reference that names its sheet keeps naming one.
    assert_eq!(text(&store, summary, 0, 0), "=Summary!C4");
    assert_eq!(number(&store, summary, 0, 0), 8.0);
}

#[test]
fn defined_names_follow_moved_cells() {
    let (mut store, data, summary) = store();
    store.set_number(data, 1, 0, 6.0, 0);
    assert!(
        store.set_named_range("Second", -1, data, 1, 0, 1, 0),
        "Second is defined"
    );
    assert!(
        store.set_named_formula("Double", -1, "=Data!$A$2 * 2"),
        "Double is defined"
    );
    store.set_formula(summary, 0, 0, "=Second+Double", 0);

    assert_eq!(
        store.move_cells(data, 1, 0, 1, 1, data, 7, 3, false),
        BLOCK_OK
    );
    store.recompute(summary);

    assert_eq!(
        store.named_formula_source("Double", -1).as_deref(),
        Some("=Data!$D$8 * 2")
    );
    assert_eq!(number(&store, summary, 0, 0), 18.0);
}

#[test]
fn losses_list_the_formulas_a_move_back_cannot_restore() {
    let (mut store, data, summary) = store();
    store.set_formula(summary, 0, 0, "=Data!C5", 0);
    store.set_formula(summary, 1, 0, "=Data!A1", 0);
    store.set_formula(summary, 2, 0, "=SUM(Data!A1:A10)", 0);

    // A1 lands on C5; A1:A10 keeps its address, and A1 follows back.
    assert_eq!(
        store
            .move_cells_losses(data, 0, 0, 1, 1, data, 4, 2, false)
            .cells(),
        [summary, 0, 0]
    );
    assert_eq!(
        store
            .move_cells_losses(data, 4, 0, 1, 1, data, 9, 0, false)
            .cells(),
        [summary, 2, 0]
    );
}

/// A blocked spill owns no cells, so the cell that blocks it can leave again,
/// as in Excel.
#[test]
fn a_cell_cut_into_a_spill_can_be_cut_out_of_it() {
    let (mut store, data, _) = store();
    store.set_formula(data, 0, 0, "=SEQUENCE(3)", 0);
    store.set_number(data, 5, 3, 7.0, 0);
    store.recompute(data);

    let into_spill = store.move_cells(data, 5, 3, 1, 1, data, 1, 0, false);
    store.recompute(data);
    assert_eq!(into_spill, BLOCK_OK);
    assert!(is_empty(&store, data, 2, 0), "the spill is blocked");

    let out_of_spill = store.move_cells(data, 1, 0, 1, 1, data, 5, 3, false);
    store.recompute(data);
    assert_eq!(out_of_spill, BLOCK_OK);
    assert_eq!(number(&store, data, 5, 3), 7.0);
    assert_eq!(number(&store, data, 1, 0), 2.0);
    assert_eq!(number(&store, data, 2, 0), 3.0);
}

/// Excel 16 cuts H2:I2 out of `H1=SEQUENCE(4,2)`: D4:E4 is empty afterwards,
/// and the spill stays. Shifting cells of a spill down or up does the same.
#[test]
fn part_of_a_spill_moves_as_empty_cells() {
    let moves = [
        ([1, 0, 1, 2], (5, 4), false),
        ([1, 0, 2, 2], (3, 0), true),
        ([3, 0, 1, 2], (2, 0), true),
    ];
    for ([row, column, rows, columns], to, shift) in moves {
        let (mut store, data, _) = store();
        store.set_formula(data, 0, 0, "=SEQUENCE(4,2)", 0);
        store.set_number(data, 5, 4, 9.0, 0);
        store.recompute(data);

        assert_eq!(
            store.move_cells(data, row, column, rows, columns, data, to.0, to.1, shift),
            BLOCK_OK
        );
        store.recompute(data);
        assert_eq!(is_empty(&store, data, 5, 4), !shift);
        let spilled = [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0], [7.0, 8.0]];
        for (row, values) in spilled.iter().enumerate() {
            for (column, &value) in values.iter().enumerate() {
                assert_eq!(number(&store, data, row, column), value);
            }
        }
    }
}

#[test]
fn a_spill_moves_with_its_formula_and_a_move_that_does_not_fit_changes_nothing() {
    let (mut store, data, _) = store();
    store.set_formula(data, 0, 0, "=SEQUENCE(3)", 0);
    store.recompute(data);

    for (rows, to_row) in [(1, ROWS), (0, 5)] {
        assert_eq!(
            store.move_cells(data, 0, 0, rows, 1, data, to_row, 0, false),
            BLOCK_INVALID
        );
    }
    assert_eq!(text(&store, data, 0, 0), "=SEQUENCE(3)");

    // The formula moves and spills again where it lands.
    assert_eq!(
        store.move_cells(data, 0, 0, 1, 1, data, 0, 4, false),
        BLOCK_OK
    );
    store.recompute(data);
    assert_eq!(text(&store, data, 0, 4), "=SEQUENCE(3)");
    assert_eq!(number(&store, data, 2, 4), 3.0);
    assert!(is_empty(&store, data, 2, 0), "the old spill is gone");
}

#[test]
fn a_cell_that_blocks_a_spill_moves_away() {
    let (mut store, data, _) = store();
    store.set_formula(data, 0, 0, "=SEQUENCE(5)", 0);
    store.set_string(data, 2, 0, "x", 0);
    store.recompute(data);
    assert_eq!(string(&store, data, 0, 0).as_deref(), Some("#SPILL!"));

    assert_eq!(
        store.move_cells(data, 2, 0, 1, 1, data, 2, 3, false),
        BLOCK_OK
    );
    store.recompute(data);
    assert_eq!(string(&store, data, 2, 3).as_deref(), Some("x"));
    assert_eq!(number(&store, data, 4, 0), 5.0);

    assert_eq!(
        store.move_cells(data, 2, 3, 1, 1, data, 2, 0, false),
        BLOCK_OK
    );
    store.recompute(data);
    assert_eq!(string(&store, data, 0, 0).as_deref(), Some("#SPILL!"));
}

#[test]
fn a_move_past_the_dirty_limit_changes_nothing() {
    let mut store = CellStore::new();
    let data = store.add_paged_sheet(COLS, ROWS, 8, 0, 3);
    store.begin_page_load();
    write_number_column(&mut store, data, 0, 0, &[1.0, 2.0, 3.0, 4.0]);
    write_number_column(&mut store, data, 1, 0, &[5.0, 6.0, 7.0, 8.0]);
    store.commit_sources();

    assert_eq!(
        store.move_cells(data, 0, 0, 2, 1, data, 0, 1, false),
        BLOCK_RESOURCE_LIMIT
    );
    assert_eq!(number(&store, data, 1, 0), 2.0);
    assert_eq!(
        store.move_cells(data, 0, 0, 2, 1, data, 1, 0, false),
        BLOCK_OK
    );
    assert_eq!(number(&store, data, 2, 0), 2.0);
}

#[test]
fn formula_text_follows_a_block_moved_on_its_sheet() {
    // A1:B3 lands on D10:E12, as a conditional-format rule's formula reads it.
    let moved = |source: &str| {
        let edit = [6, 0, 0, 3, 2, 9, 3];
        crate::formula::formula_rewrite::formula_after_edit(source, "Data", true, &edit)
    };
    assert_eq!(moved("=A1>B1+$C$1"), "=D10>E10+$C$1");
    assert_eq!(moved("=SUM(A1:B3)"), "=SUM(D10:E12)");
    assert_eq!(moved("=D11*2"), "=#REF!*2");
    assert_eq!(moved("=Other!A1"), "=Other!A1");
}
