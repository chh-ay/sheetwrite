use sheetwrite_document::Areas;

use crate::store::CellStore;
use crate::warnings::tests::store_of;

const ALL_RULES: u32 = u32::MAX;
const COLUMN_A: [u32; 4] = [0, 0, 99, 0];

#[test]
fn reads_marked_texts_as_numbers_with_their_formats() {
    let store = store_of("A1: '5 | A2: 'abc | A3: '50% | A4: =1+1 | A5: '1e3 | B1: '7");
    let percent = f64::from(crate::files::csv::EntryFormat::Percent.index());
    let scientific = f64::from(crate::files::csv::EntryFormat::Scientific.index());

    assert_eq!(
        store.numbers_stored_as_text(0, &COLUMN_A, ALL_RULES),
        [
            [0.0, 0.0, 5.0, 0.0],
            [2.0, 0.0, 0.5, percent],
            [4.0, 0.0, 1000.0, scientific],
        ]
        .concat()
    );
}

#[test]
fn ignores_the_marked_cells_of_a_selection_by_their_rules() {
    let store = store_of("A1: '5 | A2: '6 | A3: 'abc | A4: =1/0 | B1: '7");

    assert_eq!(
        store.ignored_after(0, &COLUMN_A, ALL_RULES),
        [[1, 1, 3, 0, 3, 0].as_slice(), &[3, 1, 0, 0, 1, 0]].concat()
    );
}

/// Every second row holds a number stored as text, in more rows than a sheet
/// keeps areas.
fn alternating(count: u32) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, count as usize * 2);
    store.set_sheet_name(sheet, "one", "Sheet1");
    for index in 0..count as usize {
        store.set_string(sheet, index * 2, 0, "5", 0);
    }

    store
}

#[test]
fn more_separate_numbers_than_areas_are_ignored_with_the_cells_between() {
    let count = u32::try_from(Areas::COUNT_MAX).unwrap() + 1;
    let store = alternating(count);
    let half = count / 2 * 2;
    let selected = [0, 0, half, 0, half + 2, 0, count * 2, 0];

    let after = store.ignored_after(0, &selected, ALL_RULES);

    assert_eq!(
        after,
        [3, 2, 0, 0, half, 0, half + 2, 0, count * 2 - 2, 0],
        "the row between the two selected areas stays marked"
    );
}

#[test]
fn finds_the_cells_that_stop_a_spill() {
    let store = store_of("A1: =SEQUENCE(5) | A2: 5 | A4: 7 | B1: 1");

    assert_eq!(
        store.obstructing_cells(0, 0, 0),
        [[1, 0, 1, 0], [3, 0, 3, 0]].concat()
    );
}
