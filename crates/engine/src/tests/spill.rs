//! Dynamic array spills: placement, obstruction, the spill owner budget,
//! spill references and spills sized from cells.

use super::*;
use crate::convert::{f64_from_usize, u32_from_usize, usize_from_u32};

/// A sheet with 3, 1, 3, 2 in A1:A4 and TRUE, FALSE, TRUE, TRUE in B1:B4;
/// FILTER, SORT and UNIQUE over them in D1:F1, `=A1:A4` in G1 and in H1
/// with 99 in H3 obstructing H1's spill, and `=D3` in C8; recomputed.
fn spill_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(9, 12);
    for (row, value) in [3.0, 1.0, 3.0, 2.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    for (row, value) in [true, false, true, true].into_iter().enumerate() {
        store.set_bool(sheet, row, 1, value, 0);
    }
    store.set_number(sheet, 2, 7, 99.0, 0);
    store.set_formula(sheet, 0, 3, "=FILTER(A1:A4,B1:B4)", 11);
    store.set_formula(sheet, 0, 4, "=SORT(A1:A4)", 12);
    store.set_formula(sheet, 0, 5, "=UNIQUE(A1:A4)", 13);
    store.set_formula(sheet, 0, 6, "=A1:A4", 14);
    store.set_formula(sheet, 0, 7, "=A1:A4", 15);
    store.set_formula(sheet, 7, 2, "=D3", 0);
    store.recompute(sheet);
    (store, sheet)
}

#[test]
fn dynamic_arrays_spill_their_results_below_the_anchor() {
    let (store, sheet) = spill_store();
    assert_eq!(
        [0, 1, 2].map(|row| number(&store, sheet, row, 3)),
        [3.0, 3.0, 2.0]
    );
    assert_eq!(
        [0, 1, 2, 3].map(|row| number(&store, sheet, row, 4)),
        [1.0, 2.0, 3.0, 3.0]
    );
    assert_eq!(
        [0, 1, 2].map(|row| number(&store, sheet, row, 5)),
        [3.0, 1.0, 2.0]
    );
    assert_eq!(
        [0, 1, 2, 3].map(|row| number(&store, sheet, row, 6)),
        [3.0, 1.0, 3.0, 2.0]
    );
    assert_eq!(store.formula_source(sheet, 1, 3), None);
    assert_eq!(store.spill_anchor_row(sheet, 2, 3), 0);
    assert_eq!(store.spill_anchor_col(sheet, 2, 3), 3);
}

#[test]
fn a_sheet_says_how_large_its_spills_need_it() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 6);
    let mut needed = |row, column, source: &str| {
        store.set_formula(sheet, row, column, source, 0);
        store.recompute(sheet);
        store.sheets_without_room()
    };

    assert_eq!(needed(1, 0, "=SEQUENCE(5)"), []);
    assert_eq!(needed(1, 0, "=SEQUENCE(9)"), [sheet, 10, 4]);
    assert_eq!(needed(0, 1, "=SEQUENCE(1,6)"), [sheet, 10, 7]);
    // Past Excel's last row, and past the most cells of a sheet with the rest.
    assert_eq!(needed(2, 2, "=SEQUENCE(1048576)"), [sheet, 10, 7]);
    assert_eq!(needed(2, 3, "=SEQUENCE(1,16381)"), [sheet, 10, 16384]);
    // Something is in the way of A2.
    assert_eq!(needed(4, 0, "=1"), [sheet, 6, 16384]);
}

/// A sheet of 6 rows and 4 columns with 5 and 7 in A1 and A2, once `source` is in `cell` and the
/// sheet has grown as often as it asks to; with its rows and columns then.
fn grown_for(cell: (usize, usize), source: &str) -> (CellStore, u32, [u32; 2]) {
    const ASKS_MAX: usize = 4;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 6);
    store.set_number(sheet, 0, 0, 5.0, 0);
    store.set_number(sheet, 1, 0, 7.0, 0);
    store.set_formula(sheet, cell.0, cell.1, source, 0);
    store.recompute(sheet);

    let mut size = [6, 4];
    for _ in 0..ASKS_MAX {
        let needed = store.sheets_without_room();
        let &[_, rows, columns] = needed.as_slice() else {
            assert_eq!(needed, [], "{source}");
            return (store, sheet, size);
        };

        assert!(store.resize_rows(sheet, usize_from_u32(rows)));
        assert!(store.resize_columns(sheet, usize_from_u32(columns)));
        store.recompute(sheet);
        size = [rows, columns];
    }

    panic!("{source} asks for more room each time, now at {size:?}");
}

#[test]
fn a_spill_that_no_excel_sheet_has_room_for_asks_for_none() {
    for (cell, source) in [
        ((1, 1), "=A:A*2"),
        ((1, 1), "=A:A"),
        ((1, 1), "=SORT(A:A)"),
        ((0, 1), "=VSTACK(A:A,1)"),
        ((0, 1), "=TRANSPOSE(A:A)"),
        ((2, 1), "=1:1*2"),
    ] {
        let (store, sheet, size) = grown_for(cell, source);
        assert_eq!(size, [6, 4], "{source}");
        assert_eq!(shown(&store, sheet, cell.0, cell.1), "#SPILL!", "{source}");
    }
}

#[test]
fn a_range_past_the_sheets_end_gets_room_as_far_as_it_is_written() {
    let (store, sheet, size) = grown_for((1, 1), "=A1:A15*1");
    assert_eq!(size, [16, 4]);
    assert_eq!(
        [1, 2, 15].map(|row| number(&store, sheet, row, 1)),
        [5.0, 7.0, 0.0]
    );

    // The whole columns fit from the first row, so only a column is missing.
    for source in ["=A:B*1", "=SORT(FILTER(A:B,A:A<>\"\"))"] {
        let (store, sheet, size) = grown_for((0, 3), source);
        assert_eq!(size, [6, 5], "{source}");
        assert_eq!(number(&store, sheet, 1, 3), 7.0, "{source}");
    }
}

#[test]
fn a_spill_that_follows_the_length_of_the_sheet_asks_once() {
    // The empty rows that the sheet gets are part of this result.
    let (mut store, sheet, size) = grown_for((5, 1), "=FILTER(A:A,A:A=\"\")");
    assert_eq!(size, [10, 4]);
    assert_eq!(shown(&store, sheet, 5, 1), "#SPILL!");

    // Another spill that makes the sheet longer changes nothing about that.
    store.set_formula(sheet, 0, 2, "=SEQUENCE(12)", 0);
    store.recompute(sheet);
    assert_eq!(store.sheets_without_room(), [sheet, 12, 4]);
    assert!(store.resize_rows(sheet, 12));
    store.recompute(sheet);
    assert_eq!(store.sheets_without_room(), []);

    // A new formula in its cell asks again.
    store.set_formula(sheet, 5, 1, "=SEQUENCE(9)", 0);
    store.recompute(sheet);
    assert_eq!(store.sheets_without_room(), [sheet, 14, 4]);
}

#[test]
fn a_spill_without_the_empty_rows_of_a_full_column_gets_its_room() {
    for source in ["=UNIQUE(A:A)", "=FILTER(A:A,A:A<>\"\")"] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, 3);
        for row in 0..3 {
            store.set_number(sheet, row, 0, f64_from_usize(row + 1), 0);
        }
        store.set_formula(sheet, 1, 1, source, 0);
        store.recompute(sheet);

        assert_eq!(store.sheets_without_room(), [sheet, 5, 2], "{source}");
        assert!(store.resize_rows(sheet, 5));
        store.recompute(sheet);
        assert_eq!(
            [1, 2, 3].map(|row| number(&store, sheet, row, 1)),
            [1.0, 2.0, 3.0],
            "{source}"
        );
        assert_eq!(store.sheets_without_room(), [], "{source}");
    }
}

#[test]
fn an_obstructed_spill_is_an_error_until_the_obstruction_is_cleared() {
    let (mut store, sheet) = spill_store();
    assert_eq!(string(&store, sheet, 0, 7).as_deref(), Some("#SPILL!"));
    assert_close(number(&store, sheet, 2, 7), 99.0);

    store.clear_cell(sheet, 2, 7, 0);
    store.recompute(sheet);
    assert_eq!(
        [0, 1, 2, 3].map(|row| number(&store, sheet, row, 7)),
        [3.0, 1.0, 3.0, 2.0]
    );
}

/// Recorded from Excel 16.0.20625.
#[test]
fn a_spill_in_a_table_or_into_one_is_an_error_while_the_table_is_there() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 8);
    let place_table = |store: &mut CellStore, cells| {
        let columns = [("left", "Left"), ("right", "Right")];
        assert!(set_header_table(store, ("t", "T"), sheet, cells, &columns));
    };
    place_table(&mut store, [0, 1, 3, 2]);

    store.set_formula(sheet, 2, 1, "=SEQUENCE(1,3)", 0);
    store.set_formula(sheet, 3, 1, "=SEQUENCE(1)", 0);
    store.set_formula(sheet, 1, 0, "=SEQUENCE(1,2)", 0);
    store.set_formula(sheet, 5, 0, "=SEQUENCE(1,3)", 0);
    store.set_formula(sheet, 1, 4, "=SEQUENCE(2,2)", 0);
    store.recompute(sheet);

    let is_blocked = |store: &CellStore, row, column| {
        string(store, sheet, row, column).as_deref() == Some("#SPILL!")
    };
    assert!(is_blocked(&store, 2, 1), "starts in the table");
    assert!(is_blocked(&store, 1, 0), "reaches the table");
    assert_close(number(&store, sheet, 3, 1), 1.0);
    assert_close(number(&store, sheet, 5, 2), 3.0);
    assert_close(number(&store, sheet, 2, 5), 4.0);

    place_table(&mut store, [0, 3, 3, 4]);
    assert!(is_blocked(&store, 1, 4), "the table moved over it");
    assert_eq!(store.spill_anchor_row(sheet, 2, 5), u32::MAX);
    assert_close(number(&store, sheet, 1, 1), 2.0);

    assert!(store.remove_table("t"));
    assert_close(number(&store, sheet, 2, 5), 4.0);
    assert_close(number(&store, sheet, 2, 3), 3.0);
}

#[test]
fn a_resized_spill_invalidates_a_dependent_of_its_dropped_cell() {
    let (mut store, sheet) = spill_store();
    assert_close(number(&store, sheet, 7, 2), 2.0);

    store.set_bool(sheet, 3, 1, false, 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 3), 3.0);
    assert_close(number(&store, sheet, 1, 3), 3.0);
    assert_eq!(store.get_cell(sheet, 2, 3).kind(), KIND_EMPTY);
    assert_close(number(&store, sheet, 7, 2), 0.0);
}

#[test]
fn a_range_snapshot_persists_a_spill_as_its_anchor_formula() {
    let (mut store, sheet) = spill_store();
    // FILTER now spills two rows, leaving D3 empty.
    store.set_bool(sheet, 3, 1, false, 0);
    store.recompute(sheet);

    let snapshot = store
        .capture_range(sheet, 0, 3, 3, 1)
        .expect("spill history should capture");
    assert_eq!(snapshot.kinds(), vec![KIND_FORMULA, KIND_EMPTY, KIND_EMPTY]);
    assert_eq!(snapshot.formula_sources(), vec!["=FILTER(A1:A4,B1:B4)"]);
    assert!(store.clear_range(sheet, 0, 3, 2, 3, true, false));
    store.recompute(sheet);
    assert!(store.restore_range(sheet, 0, 3, &snapshot));
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 3), 3.0);
    assert_close(number(&store, sheet, 1, 3), 3.0);
    assert_eq!(store.get_cell(sheet, 2, 3).kind(), KIND_EMPTY);
}

#[test]
fn dynamic_array_errors_and_resource_caps_fail_closed() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    for row in 0..4 {
        store.set_number(sheet, row, 0, f64_from_usize(row), 0);
        store.set_bool(sheet, row, 1, false, 0);
    }
    store.set_formula(sheet, 0, 2, "=FILTER(A1:A4,B1:B4)", 0);
    store.set_formula(sheet, 1, 2, "=FILTER(A1:A4,B1:B4,\"none\")", 0);
    store.set_formula(sheet, 2, 2, "=SORT(A1:A4,0)", 0);
    store.set_formula(sheet, 3, 2, "=UNIQUE(A1:A4,FALSE,TRUE)", 0);
    store.recompute(sheet);
    assert_eq!(string(&store, sheet, 0, 2).as_deref(), Some("#CALC!"));
    assert_eq!(string(&store, sheet, 1, 2).as_deref(), Some("none"));
    assert_eq!(string(&store, sheet, 2, 2).as_deref(), Some("#VALUE!"));
    assert_eq!(string(&store, sheet, 3, 2).as_deref(), Some("#SPILL!"));

    let full = store.add_sheet(4, 1_048_576);
    store.set_number(full, 1_048_575, 0, 7.0, 0);
    store.set_formula(full, 0, 2, "=A1:A1048576", 0);
    store.set_formula(full, 0, 3, "=A1:B1048576", 0);
    store.recompute(full);
    assert_eq!(store.get_cell(full, 1_048_575, 2).num(), 7.0);
    assert_eq!(string(&store, full, 0, 3).as_deref(), Some("#NUM!"));
}

#[test]
fn spill_ownership_budget_is_store_wide_atomic_and_released() {
    let mut store = CellStore::new();
    store.set_spill_owner_limit_for_test(5);
    let first = store.add_sheet(2, 3);
    let second = store.add_sheet(2, 3);
    for sheet in [first, second] {
        for row in 0..3 {
            store.set_number(sheet, row, 0, f64_from_usize(row) + 1.0, 0);
        }
        store.set_formula(sheet, 0, 1, "=A1:A3", 0);
    }
    store.recompute(first);
    store.recompute(second);
    assert_eq!(string(&store, second, 0, 1).as_deref(), Some("#NUM!"));
    assert_eq!(store.get_cell(second, 1, 1).kind(), KIND_EMPTY);
    assert_eq!(store.spill_anchor_row(second, 1, 1), u32::MAX);

    store.clear_cell(first, 0, 1, 0);
    store.recompute(first);
    let mut stats = StoreMemoryStats::default();
    store.sheets[SheetHandle::from_raw(first)].add_memory_stats(&mut stats);
    assert_eq!(stats.owners[SPILL_OWNERS].allocated_bytes, 0);
    store.set_number(second, 0, 0, 1.0, 0);
    store.recompute(second);
    assert_eq!(
        [0, 1, 2].map(|row| number(&store, second, row, 1)),
        [1.0, 2.0, 3.0]
    );
}

#[test]
fn rectangle_clear_releases_attempted_spill_without_disturbing_other_spills() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 6000);
    store.set_number(sheet, 4999, 0, 1.0, 0);
    store.set_formula(sheet, 0, 0, "=SEQUENCE(5000)", 0);
    store.set_formula(sheet, 0, 2, "=SEQUENCE(2,1,20)", 0);
    store.commit_sources();
    assert_eq!(string(&store, sheet, 0, 0).as_deref(), Some("#SPILL!"));

    assert!(store.clear_range(sheet, 1, 0, 5000, 0, true, false));
    assert_close(number(&store, sheet, 1, 2), 21.0);
    store.commit_sources();
    assert_close(number(&store, sheet, 4999, 0), 5000.0);
    assert_close(number(&store, sheet, 1, 2), 21.0);
}

#[test]
fn every_indexed_array_producer_reinstalls_spills_after_dependency_edits() {
    let cases = [
        ("=A1:A3", 0, 9.0, 2, 0, 3.0),
        ("=$A$1:$A$3", 0, 9.0, 2, 0, 3.0),
        ("=Rows", 0, 9.0, 2, 0, 3.0),
        ("=FILTER(A1:A3,A1:A3)", 0, 9.0, 2, 0, 3.0),
        ("=SORT(A1:A3)", 0, 2.0, 2, 0, 9.0),
        ("=UNIQUE(A1:A3)", 0, 9.0, 2, 0, 3.0),
        ("=SEQUENCE(3,1,A1,1)", 0, 9.0, 2, 0, 11.0),
        ("=TRANSPOSE(A1:A3)", 0, 9.0, 0, 2, 3.0),
        ("=TAKE(A1:A3,2)", 0, 9.0, 1, 0, 2.0),
        ("=DROP(A1:A3,1)", 1, 20.0, 1, 0, 3.0),
        ("=CHOOSECOLS(A1:B3,1)", 0, 9.0, 2, 0, 3.0),
        ("=CHOOSEROWS(A1:A3,2,3)", 1, 20.0, 1, 0, 3.0),
        ("=LET(x,A1:A3,x)", 0, 9.0, 2, 0, 3.0),
        ("=CHOOSE(1,A1:A3,SEQUENCE(3))", 0, 9.0, 2, 0, 3.0),
        ("=LET(x,CHOOSE(1,A1:A3,SEQUENCE(3)),x)", 0, 9.0, 2, 0, 3.0),
    ];

    for (source, edit_row, anchor, probe_row, probe_col, probe) in cases {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 8);
        for (row, value) in [1.0, 2.0, 3.0].into_iter().enumerate() {
            store.set_number(sheet, row, 0, value, 0);
            store.set_number(sheet, row, 1, value * 10.0, 0);
        }
        if source == "=Rows" {
            assert!(store.set_named_range("Rows", -1, sheet, 0, 0, 2, 0));
        }
        store.set_formula(sheet, 0, 4, "=0", 0);
        store.recompute(sheet);
        assert_close(number(&store, sheet, 0, 4), 0.0);
        store.set_formula(sheet, 0, 4, source, 0);
        store.recompute(sheet);
        store.set_number(
            sheet,
            edit_row,
            0,
            if edit_row == 0 { 9.0 } else { 20.0 },
            0,
        );
        store.recompute(sheet);

        assert_close(number(&store, sheet, 0, 4), anchor);
        assert_close(number(&store, sheet, probe_row, 4 + probe_col), probe);
    }
}

mod spill_query_fixtures {
    use super::*;

    #[test]
    fn spill_multi_key_sort_reads_each_output_column_and_preserves_ties() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, 4);
        store.set_formula(sheet, 0, 0, "={2,4;1,7;2,3;1,7}", 0);
        store.recompute(sheet);

        assert_eq!(
            store.sort_rows_multi(sheet, &[0, 1], &[1, 1], &[], &[], Vec::new()),
            vec![1, 3, 2, 0]
        );
        assert_eq!(
            store.sort_rows_multi(sheet, &[0, 1], &[0, 1], &[], &[], Vec::new()),
            vec![2, 0, 1, 3]
        );
    }

    #[test]
    fn spill_sort_at_radix_size_includes_anchor_and_child_only_columns() {
        const ROWS: usize = 4096;
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, ROWS);
        store.set_formula(sheet, 0, 0, "=SEQUENCE(4096,2,8192,-1)", 0);
        store.recompute(sheet);
        let ascending: Vec<u32> = (0..u32_from_usize(ROWS)).rev().collect();
        let descending: Vec<u32> = (0..u32_from_usize(ROWS)).collect();

        for column in [0, 1] {
            assert_eq!(
                store.sort_rows_multi(sheet, &[column], &[1], &[], &[], Vec::new()),
                ascending
            );
            assert_eq!(
                store.sort_rows_multi(sheet, &[column], &[0], &[], &[], Vec::new()),
                descending
            );
        }
    }
}

#[test]
fn spill_references_follow_the_current_spill_of_their_anchor() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(12, 12);
    store.set_number(sheet, 0, 9, 3.0, 0);
    store.set_formula(sheet, 0, 0, "=SEQUENCE(J1)", 0);
    store.set_formula(sheet, 0, 1, "=A1#", 0);
    store.set_formula(sheet, 0, 2, "=SUM(A1#)", 0);
    store.set_formula(sheet, 0, 3, "=ROWS(A1#)", 0);
    store.set_formula(sheet, 0, 4, "=INDEX(A1#,2)", 0);
    store.set_formula(sheet, 0, 5, "=COUNTIF(A1#,\">1\")", 0);
    store.set_formula(sheet, 0, 6, "=SUM(J1#)", 0);
    store.set_formula(sheet, 0, 7, "=J1#", 0);
    store.recompute(sheet);
    let column_b = |store: &CellStore| -> Vec<f64> {
        (0..6)
            .map(|row| store.get_cell(sheet, row, 1).num())
            .collect()
    };
    assert_eq!(column_b(&store), [1.0, 2.0, 3.0, 0.0, 0.0, 0.0]);
    let results = |store: &CellStore| -> Vec<f64> {
        (2..=5)
            .map(|column| store.get_cell(sheet, 0, column).num())
            .collect()
    };
    assert_eq!(results(&store), [6.0, 3.0, 2.0, 2.0]);
    // J1 holds a value, not a spill.
    assert_eq!(string(&store, sheet, 0, 6).as_deref(), Some("#REF!"));
    assert_eq!(string(&store, sheet, 0, 7).as_deref(), Some("#REF!"));

    store.set_number(sheet, 0, 9, 5.0, 0);
    store.recompute(sheet);
    assert_eq!(column_b(&store), [1.0, 2.0, 3.0, 4.0, 5.0, 0.0]);
    assert_eq!(results(&store), [15.0, 5.0, 2.0, 4.0]);
}

#[test]
fn spill_references_shift_with_their_anchor_and_break_when_it_is_deleted() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 12);
    store.set_formula(sheet, 2, 0, "=SEQUENCE(2)", 0);
    store.set_formula(sheet, 0, 2, "=SUM(A3#)", 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 2), 3.0);

    store.remove_rows(sheet, 1, 1);
    store.recompute(sheet);
    assert_eq!(
        store.formula_source(sheet, 0, 2).as_deref(),
        Some("=SUM(A2#)")
    );
    assert_close(number(&store, sheet, 0, 2), 3.0);

    store.remove_rows(sheet, 1, 1);
    store.recompute(sheet);
    assert_eq!(
        store.formula_source(sheet, 0, 2).as_deref(),
        Some("=SUM(#REF!)")
    );
    assert_eq!(string(&store, sheet, 0, 2).as_deref(), Some("#REF!"));
}

#[test]
fn a_spill_that_reads_a_later_one_cell_spill_sees_it() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 10);
    store.set_number(sheet, 0, 9, 1.0, 0);
    store.set_formula(sheet, 0, 1, "=SORT(A3#,1,-1)", 0);
    store.set_formula(sheet, 2, 0, "=SEQUENCE(J1)", 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 1), 1.0);

    // Growing from one cell to two and shrinking back both reach the reader.
    store.set_number(sheet, 0, 9, 2.0, 0);
    store.recompute(sheet);
    assert_eq!(
        (number(&store, sheet, 0, 1), number(&store, sheet, 1, 1)),
        (2.0, 1.0)
    );
    store.set_number(sheet, 0, 9, 1.0, 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 1), 1.0);
    assert_eq!(store.get_cell(sheet, 1, 1).kind(), KIND_EMPTY);
}

/// Array formulas whose size comes from a cell all spill in one pass: each is
/// charged against the pass budget for what it produces, not for the largest
/// possible spill.
#[test]
fn array_sizes_read_from_cells_spill_in_every_formula_of_a_pass() {
    let sources = [
        "=SEQUENCE($J$1)",
        "=SEQUENCE($J$1)*2",
        "=SEQUENCE($J$1,1,10)+0",
        "=CHOOSEROWS($I$1:$I$20,$J$1,1)",
        "=CHOOSECOLS($I$1:$I$3,$J$1/$J$1)",
        "=INDEX(SEQUENCE($J$1,2),0,1)",
        "=MUNIT($J$1)",
        "=EXPAND($I$1:$I$2,$J$1)",
        "=MAKEARRAY($J$1,1,LAMBDA(r,c,r))",
        "=WRAPROWS($I$1:$I$6,$J$1)",
    ];

    for source in sources {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(10, 60);
        store.set_number(sheet, 0, 9, 3.0, 0);
        for row in 0..20 {
            store.set_number(sheet, row, 8, f64_from_usize(row + 1), 0);
        }
        // Six copies stacked in column A, far enough apart to spill freely.
        for copy in 0..6 {
            store.set_formula(sheet, copy * 8, 0, source, 0);
        }
        store.recompute(sheet);

        for copy in 0..6 {
            let anchor = copy * 8;
            assert_eq!(
                string(&store, sheet, anchor, 0),
                None,
                "{source} copy {copy}"
            );
            assert_eq!(
                store.spill_anchor_row(sheet, anchor + 1, 0),
                u32_from_usize(anchor),
                "{source} copy {copy}"
            );
        }
    }
}

/// The pass budget still stops a pass whose arrays really pass it: three
/// arrays of 900,000 cells sized from a cell, each obstructed so that none
/// installs, spend it with the third.
#[test]
fn array_sizes_read_from_cells_still_spend_the_pass_budget() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 1_000_000);
    store.set_number(sheet, 0, 3, 900_000.0, 0);
    for column in 0..3 {
        store.set_formula(sheet, 0, column, "=SEQUENCE($D$1)", 0);
        store.set_number(sheet, 5, column, 1.0, 0);
    }
    store.recompute(sheet);

    let errors = (0..3)
        .map(|column| string(&store, sheet, 0, column))
        .collect::<Vec<_>>();
    assert_eq!(
        errors,
        ["#SPILL!", "#SPILL!", "#NUM!"].map(|error| Some(error.to_owned()))
    );
}

#[test]
fn a_spill_goes_when_its_source_on_another_sheet_is_deleted() {
    let mut store = CellStore::new();
    let source = store.add_sheet(3, 6);
    let reader = store.add_sheet(3, 6);
    store.set_sheet_name(source, "source", "Source");
    store.set_sheet_name(reader, "reader", "Reader");
    store.set_number(source, 1, 1, 7.0, 0);
    store.set_formula(reader, 1, 1, "=Source!B2:B4*2", 0);
    store.set_formula(reader, 0, 0, "=SUM(B3:B4)+COUNT(B3:B4)", 0);
    store.recompute(reader);
    assert_eq!(store.get_cell(reader, 1, 1).num(), 14.0);
    assert_eq!(store.get_cell(reader, 0, 0).num(), 2.0);

    assert!(store.remove_cols(source, 1, 1).is_some());
    store.recompute_changed();

    assert_eq!(
        store.get_cell(reader, 1, 1).string().as_deref(),
        Some("#REF!")
    );
    for row in 2..4 {
        assert_eq!(store.get_cell(reader, row, 1).kind(), 0, "row {row}");
    }
    assert_eq!(store.get_cell(reader, 0, 0).num(), 0.0);
}

/// A deletion that leaves XLOOKUP a list of one cell lets it return its whole
/// return range, as the same formula typed anew does.
#[test]
fn xlookup_follows_a_list_that_shrinks_to_one_cell() {
    const FORMULA_ROW: usize = 20;
    const EDITED: usize = 6;
    const TYPED: usize = 9;
    let cases = [
        ("=XLOOKUP(3,A2:A3,C8:C9)", "=XLOOKUP(3,A2,C7:C8)"),
        ("=XLOOKUP(99,A2:A3,C8:C9,B2:B3)", "=XLOOKUP(99,A2,C7:C8,B2)"),
        (
            "=IFERROR(XLOOKUP(3,A2:A3,C8:C9),0)",
            "=IFERROR(XLOOKUP(3,A2,C7:C8),0)",
        ),
        ("=XLOOKUP(3,A2:A3,C8:C9)*2", "=XLOOKUP(3,A2,C7:C8)*2"),
        (
            "=ROWS(XLOOKUP(3,A2:A3,C8:C9))",
            "=ROWS(XLOOKUP(3,A2,C7:C8))",
        ),
    ];
    for (formula, after_deletion) in cases {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(14, 40);
        let fill_row = |store: &mut CellStore, row: usize| {
            for (column, factor) in [1.0, 10.0, 100.0].into_iter().enumerate() {
                store.set_number(sheet, row, column, (row + 1) as f64 * factor, 0);
            }
        };
        for row in 0..12 {
            fill_row(&mut store, row);
        }
        store.set_formula(sheet, FORMULA_ROW, EDITED, formula, 0);
        store.recompute(sheet);

        let shows = |store: &CellStore, row: usize, column: usize| {
            [0, 1, 2].map(|down| shown(store, sheet, row + down, column))
        };
        let before = shows(&store, FORMULA_ROW, EDITED);

        store.remove_rows(sheet, 1, 1);
        store.set_formula(sheet, FORMULA_ROW - 1, TYPED, after_deletion, 0);
        store.recompute(sheet);
        assert_eq!(
            shows(&store, FORMULA_ROW - 1, EDITED),
            shows(&store, FORMULA_ROW - 1, TYPED),
            "{formula}"
        );

        // Undo puts the row back, and the formula whose references it lost.
        store.add_rows(sheet, 1, 1);
        fill_row(&mut store, 1);
        store.set_formula(sheet, FORMULA_ROW, EDITED, formula, 0);
        store.recompute(sheet);
        assert_eq!(shows(&store, FORMULA_ROW, EDITED), before, "{formula}");
    }
}

/// The parser reuses the tree of an earlier formula of the same form, whose
/// ranges can have another size.
#[test]
fn xlookups_of_one_form_each_return_as_many_cells_as_their_range() {
    const WIDE: &str = "=XLOOKUP(A2,A1:A4,B1:C4)";
    const NARROW: &str = "=XLOOKUP(A2,A1:A4,B1:B4)";
    for (first, last, expected) in [(WIDE, NARROW, ["20", ""]), (NARROW, WIDE, ["20", "200"])] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(12, 12);
        for row in 0..4 {
            for (column, factor) in [1.0, 10.0, 100.0].into_iter().enumerate() {
                store.set_number(sheet, row, column, (row + 1) as f64 * factor, 0);
            }
        }
        for (row, formula) in [first, first, last].into_iter().enumerate() {
            store.set_formula(sheet, row + 5, 6, formula, 0);
        }
        store.recompute(sheet);
        assert_eq!(
            [6, 7].map(|column| shown(&store, sheet, 7, column)),
            expected,
            "{last} after {first}"
        );
    }
}
