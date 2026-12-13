//! Cell storage invariants: the dense ceiling, NaN boxing, string collection
//! and bounds checks on the public interface.

use super::*;

fn put_number(sheet: &mut SheetData, row: usize, column: usize, value: f64) {
    let number = cells::SourceCell::new(KIND_NUMBER, encode_num(value), 0);
    assert!(
        sheet.write_cell(row, column, number, None),
        "the number is written"
    );
}

/// The store caps growth below the ceiling, so only these calls reach the
/// overflow and ceiling checks of a dense grid.
#[test]
fn dense_grids_refuse_overflowing_and_oversized_cell_counts() {
    assert_eq!(
        checked_dense_cell_count(1, MAX_DENSE_CELLS),
        Some(MAX_DENSE_CELLS)
    );
    assert_eq!(checked_dense_cell_count(1, MAX_DENSE_CELLS + 1), None);
    assert_eq!(checked_dense_cell_count(usize::MAX, 2), None);
    assert_eq!(
        checked_dense_cell_count(usize::MAX.div_euclid(2) + 1, 2),
        None
    );
    assert!(SheetData::try_new(usize::MAX, 2).is_err());

    // Clearing forgets a large set of dirty cells.
    let mut sheet = SheetData::try_new(2, 2).unwrap();
    sheet
        .formulas
        .mark_cells_dirty((0..5_000).map(|row| (row, 0)));
    sheet.formulas.clear_dirty();
    assert!(!sheet.formulas.has_dirty());
}

/// Runs `calls` on a store with one 2x2 sheet and requires them not to
/// panic, including the assertions they make.
fn assert_no_panic(calls: impl FnOnce(&mut CellStore, u32)) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 2);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        calls(&mut store, sheet);
    }));
    assert!(result.is_ok(), "the calls do not panic");
}

#[test]
fn edits_on_a_missing_sheet_or_outside_a_sheet_do_not_panic() {
    assert_no_panic(|store, sheet| {
        store.set_number(99, 0, 0, 1.0, 0);
        store.set_number(sheet, 9, 0, 1.0, 0);
        store.set_number(sheet, usize::MAX, 0, 1.0, 0);
        store.set_bool(sheet, usize::MAX, 0, true, 0);
        store.set_string(sheet, 0, 9, "x", 0);
        store.clear_cell(sheet, 9, 9, 0);
        store.set_formula(sheet, 9, 0, "=A1", 0);
        store.add_rows(99, 0, 1);
        store.remove_rows(99, 0, 1);
        store.insert_cols(99, 0, 1);
        store.remove_cols(99, 0, 1);
        store.set_sheet_name(99, "missing", "Missing");
        store.mark_range_clean(99, 0, 1, 0, 1);
        store.set_bool(99, 0, 0, true, 0);
        store.set_conditional_rules(99, &[], &[], &[], Vec::new(), &[], &[], Vec::new(), &[]);
        store.commit_sources();
    });
}

#[test]
fn empty_edits_and_deletes_past_the_last_row_or_column_change_nothing() {
    assert_no_panic(|store, sheet| {
        store.set_number(sheet, 1, 1, 9.0, 0);
        store.add_rows(sheet, 1, 0);
        store.remove_rows(sheet, 2, 1);
        store.remove_rows(sheet, 0, 0);
        store.insert_cols(sheet, 1, 0);
        store.remove_cols(sheet, 2, 1);
        store.remove_cols(sheet, 0, 0);
        assert_eq!(store.get_cell(sheet, 1, 1).num(), 9.0);
    });
}

#[test]
fn queries_on_a_missing_sheet_return_empty_results() {
    assert_no_panic(|store, _| {
        assert_eq!(store.get_cell(99, 0, 0).kind(), KIND_EMPTY);
        assert!(!store.is_paged(99));
        assert_eq!(store.paged_stats(99), vec![0.0; 6]);
        assert_eq!(store.cell_state(99, 0, 0), 0);
        assert!(!store.is_fully_loaded(99));
        assert!(!store.range_fully_loaded(99, 0, 0, 0, 0));
        assert_eq!(store.row_count(99), 0);
        assert_eq!(store.col_count(99), 0);
        assert_eq!(store.formula_source(99, 0, 0), None);
        assert_eq!(store.aggregate(99, 0, 0), 0.0);
        assert!(store
            .sort_rows(SheetHandle::from_raw(99), 0, true)
            .is_empty());
        assert!(store.filter_rows(99, 0, "x").is_empty());
        assert!(store.search(99, &[0], "x", true, false, false).is_empty());
        assert_eq!(store.get_window(99, 0, 1, &[0]).n_rows(), 0);
    });
}

#[test]
fn queries_past_the_last_row_or_column_or_string_return_empty_results() {
    assert_no_panic(|store, sheet| {
        assert_eq!(store.paged_stats(sheet), vec![0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        assert_eq!(store.cell_state(sheet, 9, 9), 0);
        assert!(store.is_fully_loaded(sheet));
        assert_eq!(
            store.pool_strings(&[NO_STRING, u32::MAX]),
            vec![String::new(), String::new()]
        );
        assert_eq!(store.get_cell(sheet, 9, 0).kind(), KIND_EMPTY);
        assert_eq!(store.aggregate(sheet, 9, 0), 0.0);
        assert!(store
            .sort_rows(SheetHandle::from_raw(sheet), 9, true)
            .is_empty());
        assert!(store.filter_rows(sheet, 9, "x").is_empty());
    });
}

#[test]
fn range_sheet_and_name_edits_with_missing_targets_are_refused() {
    assert_no_panic(|store, sheet| {
        let snapshot = store.capture_range(sheet, 0, 0, 1, 1).unwrap();
        assert_eq!(
            store.set_block_packed(
                99,
                0,
                0,
                1,
                1,
                &[KIND_EMPTY],
                &[0.0],
                &[],
                &[0],
                &[0],
                &[],
                Vec::new(),
                &[],
                &[],
            ),
            store::BLOCK_INVALID
        );
        assert!(!store.clear_range(99, 0, 0, 0, 0, true, true));
        assert!(store.range_style_ids(99, 0, 0, 0, 0).is_empty());
        assert!(!store.remap_range_styles(99, 0, 0, 0, 0, &[], &[]));
        assert!(store.capture_range(99, 0, 0, 1, 1).is_none());
        assert!(!store.restore_range(99, 0, 0, &snapshot));
        assert!(!store.rename_sheet(99, "missing", "Missing"));
        assert!(!store.remove_sheet(99));
        assert!(!store.set_named_range("", -1, sheet, 0, 0, 0, 0));
        assert!(!store.remove_named_range("missing", -1));
        assert!(!store.recompute_volatile(f64::NAN));
        assert!(store.set_formula(99, 0, 0, "=1", 0).is_nan());
    });
}

#[test]
fn nan_box_canonicalizes_hostile_string_tag_patterns() {
    let hostile = [
        0xFFFC_0000_0000_0000,
        0xFFFC_0000_0000_0001,
        0xFFFC_0000_FFFF_FFFE,
        0xFFFC_FFFF_1234_5678,
    ];
    let mut sheet = SheetData::try_new(1, hostile.len()).unwrap();
    for (row, bits) in hostile.into_iter().enumerate() {
        let value = f64::from_bits(bits);
        assert!(value.is_nan());
        put_number(&mut sheet, row, 0, value);
        let index = sheet.cells.index(row, 0);
        let payload = sheet.cells.source_payload_at(index);
        assert_eq!(payload, encode_num(f64::NAN));
        assert!(!payload_is_str(payload));
        assert_eq!(sheet.cells.str_id_at(index), NO_STRING);
        assert!(sheet.cells.num_at(index).is_nan());
    }
}

/// A 3x3 sheet whose A1 holds literal text, B1 a formula's text and B2:B3 a
/// spilled text array; recomputed.
fn surviving_text_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 3);
    store.set_string(sheet, 0, 0, "literal survivor", 0);
    store.set_formula(sheet, 0, 1, "=\"formula survivor\"", 0);
    store.set_formula(sheet, 1, 1, "={\"spill anchor\";\"spill child\"}", 0);
    store.recompute(sheet);
    (store, sheet)
}

/// Overwrites A3 with 4,000 long texts in one mutation left uncommitted.
fn write_uncommitted_strings(store: &mut CellStore, sheet: u32) {
    store.begin_mutation();
    for edit in 0..4_000 {
        store.set_string(
            sheet,
            2,
            0,
            &format!("uncommitted-{edit}-{}", "x".repeat(128)),
            0,
        );
    }
}

/// Overwrites A3 with 4,000 long texts tagged `cycle`, committing each.
fn commit_string_overwrites(store: &mut CellStore, sheet: u32, cycle: usize) {
    for edit in 0..4_000 {
        store.begin_mutation();
        store.set_string(
            sheet,
            2,
            0,
            &format!("{cycle}-{edit}-{}", "x".repeat(128)),
            0,
        );
        store.commit_sources();
    }
}

/// Clears A3 in one committed mutation.
fn commit_clear(store: &mut CellStore, sheet: u32) {
    store.begin_mutation();
    store.clear_cell(sheet, 2, 0, 0);
    store.commit_sources();
}

#[test]
fn string_collection_waits_for_a_commit_and_bounds_committed_overwrites() {
    let (mut store, sheet) = surviving_text_store();
    // An undo snapshot holds its text through every collection below.
    let _snapshot = store.capture_range(sheet, 0, 0, 3, 3).unwrap();
    write_uncommitted_strings(&mut store, sheet);
    store.compact_string_storage();
    assert_eq!(store.string_pool_epoch(), 0);
    store.commit_sources();
    assert!(store.string_pool_epoch() > 0);
    for cycle in 0..4 {
        commit_string_overwrites(&mut store, sheet, cycle);
        let memory = store.memory_stats();
        let utf8_bytes = memory[3 + memory::STRING_POOL_UTF8 * 3];
        let span_bytes = memory[3 + memory::STRING_POOL_SPANS * 3];
        assert!(utf8_bytes + span_bytes < 600_000.0);
        commit_clear(&mut store, sheet);
    }
    assert!(store.string_pool_epoch() > 0);
}

#[test]
fn string_collection_preserves_literal_formula_and_spilled_text() {
    let (mut store, sheet) = surviving_text_store();
    let snapshot = store.capture_range(sheet, 0, 0, 3, 3).unwrap();
    write_uncommitted_strings(&mut store, sheet);
    store.compact_string_storage();
    store.commit_sources();
    for cycle in 0..4 {
        commit_string_overwrites(&mut store, sheet, cycle);
        commit_clear(&mut store, sheet);
    }
    store.compact_string_storage();
    assert_eq!(
        string(&store, sheet, 0, 0).as_deref(),
        Some("literal survivor")
    );
    assert_eq!(
        string(&store, sheet, 0, 1).as_deref(),
        Some("formula survivor")
    );
    assert_eq!(string(&store, sheet, 1, 1).as_deref(), Some("spill anchor"));
    assert_eq!(string(&store, sheet, 2, 1).as_deref(), Some("spill child"));
    let redo = store.capture_range(sheet, 0, 0, 3, 3).unwrap();
    store.clear_range(sheet, 0, 0, 2, 2, true, true);
    store.compact_string_storage();
    assert!(store.restore_range(sheet, 0, 0, &snapshot));
    store.recompute(sheet);
    assert_eq!(string(&store, sheet, 2, 1).as_deref(), Some("spill child"));
    store.compact_string_storage();
    assert!(store.restore_range(sheet, 0, 0, &redo));
    store.recompute(sheet);
    assert_eq!(
        string(&store, sheet, 0, 1).as_deref(),
        Some("formula survivor")
    );
}
