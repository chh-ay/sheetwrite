use super::{CellRange, CellStore, ClippedRange, SheetHandle};

/// `1:100` must cost its filled columns, not all 16,384, in both kinds of
/// storage; the cut may be late, but never early.
#[test]
fn whole_rows_end_with_their_last_filled_column() {
    const COLUMNS: usize = 16_384;
    for rows in [200, 10_000] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(COLUMNS, rows);
        store.set_number(sheet, 0, 0, 1.0, 0);
        store.set_number(sheet, 99, 4, 5.0, 0);
        let first_rows = CellRange {
            sheet: SheetHandle::from_raw(sheet),
            row_start: 0,
            col_start: 0,
            row_end: 99,
            col_end: 16_383,
        };

        let clipped = ClippedRange::of(&store, first_rows).expect("the sheet exists");

        assert_eq!((clipped.rows, clipped.columns), (100, 5), "{rows} rows");
    }
}
