use crate::store::CellStore;

fn two_sheets() -> CellStore {
    let mut store = CellStore::new();
    store.add_paged_sheet(2, 8, 4, 0, 10);
    store.add_sheet(2, 8);
    store
}

#[test]
#[should_panic(expected = "outside the sheet")]
fn cells_past_the_end_are_not_unloaded() {
    two_sheets().unload_range(0, 7, 0, 8, 1);
}

#[test]
#[should_panic(expected = "not paged")]
fn cells_of_a_sheet_that_holds_all_of_them_are_not_unloaded() {
    two_sheets().unload_range(1, 0, 0, 1, 1);
}

#[test]
#[should_panic(expected = "an edit starts inside another")]
fn an_edit_does_not_begin_inside_another() {
    let mut store = two_sheets();
    store.begin_mutation();
    store.begin_mutation();
}
