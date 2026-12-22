use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

#[test]
fn an_edit_taken_back_leaves_the_same_cells_unsaved() {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(3, 40, 0, 1 << 20, 4).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    let handle = SheetHandle::from_raw(sheet);
    store.begin_page_load();
    for row in 0..40 {
        for column in 0..3 {
            store.set_number(sheet, row, column, 1.0, 0);
        }
    }
    store.commit_sources();
    let first = store.begin_mutation();
    store.set_number(sheet, 5, 0, 50.0, 0);
    store.commit_sources();
    store.begin_mutation();
    store.set_number(sheet, 6, 1, 60.0, 0);
    store.commit_sources();
    let before = store.unsaved_cells(handle);
    store.keep_unsaved_cells();

    // The edit takes one unsaved cell away, and adds others up to the limit.
    store.begin_mutation();
    assert!(store.clear_range(sheet, 5, 0, 7, 0, true, true));
    store.commit_sources();
    store.begin_rollback();
    store.begin_mutation();
    for (row, value) in [(5, 50.0), (6, 1.0), (7, 1.0)] {
        store.set_number(sheet, row, 0, value, 0);
    }
    store.commit_sources();
    store.end_rollback();

    assert_eq!(store.unsaved_cells(handle), before);
    // Each cell still belongs to the edit that the host is saving.
    store.acknowledge_revision(first);
    assert_eq!(store.unsaved_cells(handle), [(6, 1)].into());
    assert_eq!(store.get_cell(sheet, 5, 0).num, 50.0);
}
