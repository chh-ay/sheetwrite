//! Block writes and range snapshots: admission of malformed input, packed
//! text, sparse blocks and saved pivot text.

use super::*;
use crate::convert::u32_from_usize;

/// A 2x3 sheet with 5 in A1, `=A1+1` in A2 and `tail` in B3, styled 11,
/// 12 and 13; recomputed.
fn snapshot_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 3);
    store.set_number(sheet, 0, 0, 5.0, 11);
    store.set_formula(sheet, 1, 0, "=A1+1", 12);
    store.set_string(sheet, 2, 1, "tail", 13);
    store.recompute(sheet);
    (store, sheet)
}

/// The styles of A1, A2 and B3.
fn written_styles(store: &CellStore, sheet: u32) -> [u32; 3] {
    [
        store.get_cell(sheet, 0, 0).style(),
        store.get_cell(sheet, 1, 0).style(),
        store.get_cell(sheet, 2, 1).style(),
    ]
}

/// Clears A1:B3, compacts the string pool and restores `snapshot` there;
/// recomputed.
fn clear_and_restore(store: &mut CellStore, sheet: u32, snapshot: &RangeSnapshot) {
    assert!(
        store.clear_range(sheet, 0, 0, 2, 1, true, true),
        "the range clears"
    );
    store.compact_string_storage();
    assert!(
        store.restore_range(sheet, 0, 0, snapshot),
        "the snapshot restores"
    );
    store.recompute(sheet);
}

#[test]
fn a_range_snapshot_captures_sources_styles_and_text_past_a_clear() {
    let (mut store, sheet) = snapshot_store();
    let formula_source = store
        .formula_source(sheet, 1, 0)
        .expect("formula source should be available before capture");
    let snapshot = store.capture_range(sheet, 0, 0, 3, 2).unwrap();
    let snapshot_numbers = snapshot.numbers();
    assert_close(snapshot_numbers[0], 5.0);
    // History captures the written source, never the calculated scalar.
    assert_close(snapshot_numbers[1], 0.0);
    assert_eq!(snapshot.texts(), vec!["", "", "", "", "", "tail"]);
    assert!(store.range_fully_loaded(sheet, 0, 0, 2, 1));
    assert_eq!(snapshot.formula_offsets(), vec![1, 0]);
    assert_eq!(snapshot.kinds().len(), 6);
    assert_eq!(snapshot.style_ids(), vec![11, 12, 0, 0, 0, 13]);
    assert_eq!(snapshot.formula_sources(), vec![formula_source.clone()]);
    assert!(snapshot.byte_length() >= 6 + 6 * 8 + 6 * 4 + formula_source.len());
    assert_eq!(store.get_cell(sheet, 1, 0).style(), 12);
    assert!(store.clear_range(sheet, 0, 0, 2, 1, true, true));
    assert!(store.formula_source(sheet, 1, 0).is_none());
    assert!(string(&store, sheet, 2, 1).is_none());
    store.compact_string_storage();
    assert_eq!(snapshot.texts()[5], "tail");
}

#[test]
fn opaque_range_snapshot_round_trip_preserves_cell_behavior() {
    let (mut store, sheet) = snapshot_store();
    let number_before = number(&store, sheet, 0, 0);
    let formula_value_before = number(&store, sheet, 1, 0);
    let formula_source_before = store
        .formula_source(sheet, 1, 0)
        .expect("formula source should be available before capture");
    let text_before = string(&store, sheet, 2, 1);
    let styles_before = written_styles(&store, sheet);

    let snapshot = store.capture_range(sheet, 0, 0, 3, 2).unwrap();
    clear_and_restore(&mut store, sheet, &snapshot);

    assert_close(number(&store, sheet, 0, 0), number_before);
    assert_close(number(&store, sheet, 1, 0), formula_value_before);
    assert_eq!(
        store.formula_source(sheet, 1, 0).as_deref(),
        Some(formula_source_before.as_str())
    );
    assert_eq!(string(&store, sheet, 2, 1), text_before);
    assert_eq!(written_styles(&store, sheet), styles_before);
}

#[test]
fn a_restored_formula_recalculates_from_an_edited_input_and_keeps_its_style() {
    let (mut store, sheet) = snapshot_store();
    let styles_before = written_styles(&store, sheet);
    let snapshot = store.capture_range(sheet, 0, 0, 3, 2).unwrap();
    clear_and_restore(&mut store, sheet, &snapshot);

    store.set_number(sheet, 0, 0, 8.0, styles_before[0]);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 1, 0), 9.0);
    assert_eq!(store.get_cell(sheet, 1, 0).style(), styles_before[1]);
}

/// Nobody knows what such a cell holds, so putting a blank there would lose it.
#[test]
fn a_cell_that_was_not_loaded_is_not_loaded_after_a_restore() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(1, 8, 4, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    write_number_column(&mut store, sheet, 0, 0, &[1.0, 2.0, 3.0, 4.0]);
    assert!(store.range_fully_loaded(sheet, 0, 0, 3, 0));
    assert!(!store.range_fully_loaded(sheet, 4, 0, 4, 0));

    let snapshot = store.capture_range(sheet, 0, 0, 8, 1).unwrap();
    assert!(store.clear_range(sheet, 0, 0, 7, 0, true, true));
    assert!(store.restore_range(sheet, 0, 0, &snapshot));

    assert_close(number(&store, sheet, 3, 0), 4.0);
    assert!(store.range_fully_loaded(sheet, 0, 0, 3, 0));
    for row in 4..8 {
        assert!(!store.range_fully_loaded(sheet, row, 0, row, 0));
    }
}

#[test]
fn a_range_that_moves_to_another_store_is_the_same_there() {
    let (mut store, sheet) = snapshot_store();
    let bytes = store.capture_range(sheet, 0, 0, 3, 2).unwrap().to_bytes();
    let moved = RangeSnapshot::from_bytes(&bytes).unwrap();
    assert!(RangeSnapshot::from_bytes(&bytes[..bytes.len() - 1]).is_none());

    let styles_before = written_styles(&store, sheet);
    clear_and_restore(&mut store, sheet, &moved);

    assert_close(number(&store, sheet, 1, 0), 6.0);
    assert_eq!(string(&store, sheet, 2, 1).as_deref(), Some("tail"));
    assert_eq!(written_styles(&store, sheet), styles_before);
}

#[test]
fn mixed_block_owns_formula_sources_and_recomputes_once() {
    let mut store = CellStore::new();
    let _earlier_sheet = store.add_sheet(1, 1);
    let sheet = store.add_sheet(2, 2);
    store.set_sheet_name(sheet, "s1", "Sheet 1");
    assert_eq!(
        store.set_block_packed(
            sheet,
            0,
            0,
            2,
            2,
            &[KIND_NUMBER, KIND_EMPTY, KIND_EMPTY, KIND_STRING],
            &[2.0, 0.0, 0.0, 0.0],
            b"tail",
            &[0, 4],
            &[1, 2, 3, 4],
            &[1, 2],
            vec!["=A1*3".to_owned(), "=B1".to_owned()],
        ),
        0
    );
    store.commit_sources();

    assert_close(number(&store, sheet, 0, 1), 6.0);
    assert_close(number(&store, sheet, 1, 0), 6.0);
    assert_eq!(store.formula_source(sheet, 0, 1).as_deref(), Some("=A1*3"));

    let sources = store.capture_sources(sheet, 0, 0, 2, 2).unwrap();
    assert_eq!(sources.formula_offsets(), vec![1, 2]);
    assert_eq!(sources.formula_sources(), vec!["=A1*3", "=B1"]);

    let reordered = store
        .capture_sources_for_rows(sheet, &[1, 0], &[1, 0])
        .unwrap();
    assert_eq!(reordered.formula_offsets(), vec![1, 2]);
    assert_eq!(reordered.formula_sources(), vec!["=B1", "=A1*3"]);
    assert!(store.capture_sources_for_rows(sheet, &[2], &[0]).is_none());

    assert_eq!(
        store.set_sparse_block(
            sheet,
            0,
            0,
            2,
            2,
            &[0],
            &[KIND_NUMBER],
            &[4.0],
            &[],
            &[0],
            &[1],
            &[],
            Vec::new()
        ),
        0
    );
    store.commit_sources();
    assert_close(number(&store, sheet, 0, 1), 12.0);
    assert_close(number(&store, sheet, 1, 0), 12.0);
}

#[test]
fn sparse_block_reads_packed_text_for_string_entries_only() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 4);
    let text = "héllo日本";
    let split = u32_from_usize("héllo".len());

    // Entries in offset order 3, 0, 1: a string, a number, a string.
    assert_eq!(
        store.set_sparse_block(
            sheet,
            0,
            0,
            4,
            1,
            &[3, 0, 1],
            &[KIND_STRING, KIND_NUMBER, KIND_STRING],
            &[0.0, 7.0, 0.0],
            text.as_bytes(),
            &[0, split, u32_from_usize(text.len())],
            &[0, 0, 0],
            &[],
            Vec::new()
        ),
        0
    );
    assert_eq!(string(&store, sheet, 3, 0).as_deref(), Some("héllo"));
    assert_close(number(&store, sheet, 0, 0), 7.0);
    assert_eq!(string(&store, sheet, 1, 0).as_deref(), Some("日本"));

    // A bound inside a multi-byte character is rejected before any write.
    assert_eq!(
        store.set_sparse_block(
            sheet,
            0,
            0,
            4,
            1,
            &[1, 2],
            &[KIND_STRING, KIND_STRING],
            &[0.0, 0.0],
            "é".as_bytes(),
            &[0, 1, 2],
            &[0, 0],
            &[],
            Vec::new()
        ),
        2
    );
    assert_eq!(string(&store, sheet, 1, 0).as_deref(), Some("日本"));
    assert_eq!(string(&store, sheet, 2, 0), None);
}

const INVALID_SOURCE_STATUS: u32 = 2;

#[test]
fn column_major_block_input_rejects_metadata_that_row_major_rejects() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 2);
    // Two string cells but only one packed string.
    assert_eq!(
        store.set_column_block_packed(
            sheet,
            0,
            0,
            2,
            1,
            &[KIND_STRING, KIND_STRING],
            &[0.0, 0.0],
            b"x",
            &[0, 1],
            &[0, 0],
            &[],
            Vec::new()
        ),
        INVALID_SOURCE_STATUS
    );
    // Out-of-bounds formula offset.
    assert_eq!(
        store.set_column_block_packed(
            sheet,
            0,
            0,
            1,
            1,
            &[KIND_EMPTY],
            &[0.0],
            &[],
            &[0],
            &[0],
            &[4],
            vec!["=A1".to_owned()]
        ),
        INVALID_SOURCE_STATUS
    );
    // Duplicate source offset.
    assert_eq!(
        store.set_column_block_packed(
            sheet,
            0,
            0,
            2,
            1,
            &[KIND_EMPTY, KIND_EMPTY],
            &[0.0, 0.0],
            &[],
            &[0],
            &[0, 0],
            &[0, 0],
            vec!["=A1".to_owned(), "=A2".to_owned()]
        ),
        INVALID_SOURCE_STATUS
    );
}

#[test]
fn rejected_packed_text_adds_nothing_to_the_string_pool() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(2, 8, 4, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    let write = |store: &mut CellStore, text: &str, offsets: &[u32]| {
        store.set_block_packed(
            sheet,
            0,
            0,
            1,
            2,
            &[KIND_STRING, KIND_STRING],
            &[0.0, 0.0],
            text.as_bytes(),
            offsets,
            &[0, 0],
            &[],
            Vec::new(),
        )
    };
    // Two string cells but one packed string.
    assert_eq!(write(&mut store, "ab", &[0, 2]), 2);
    // A bound inside the two-byte `é`.
    assert_eq!(write(&mut store, "éa", &[0, 1, 3]), 2);
    assert!(
        store.strings.get(0).is_none(),
        "a rejected block interned text"
    );

    assert_eq!(write(&mut store, "éa", &[0, 2, 3]), 0);
    assert_eq!(string(&store, sheet, 0, 0).as_deref(), Some("é"));
    assert_eq!(string(&store, sheet, 0, 1).as_deref(), Some("a"));
}
