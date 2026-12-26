//! Pivots on cells that their sheet doesn't store yet.

use super::*;

#[test]
fn a_pivot_past_the_stored_cells_is_placed_if_the_sheet_can_grow() {
    let (mut store, source, output) = fixture(12);
    let behind = PivotPayload {
        anchor: (40, 40),
        ..fixture_pivot(source, 12, &[SUM])
    };
    assert!(store.set_pivots(output, &behind.numbers(), vec!["behind".into()]));
    store.recompute(output);
    assert_eq!(store.pivot_status(output)[STATUS_ERROR], 0);
    assert_ne!(store.get_cell(output, 41, 41).kind(), KIND_EMPTY);

    // No sheet can store all columns down to Excel's last row.
    let (mut store, source, output) = fixture(12);
    store.insert_cols(output, 32, 16_384 - 32);
    let far = PivotPayload {
        anchor: (1_048_575, 0),
        ..fixture_pivot(source, 12, &[SUM])
    };
    assert!(store.set_pivots(output, &far.numbers(), vec!["far".into()]));
    store.recompute(output);
    assert_eq!(store.pivot_status(output)[STATUS_ERROR], spill_status());
}
