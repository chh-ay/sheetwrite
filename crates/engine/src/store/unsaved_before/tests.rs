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
    for (row, value) in [(5, 50.0), (6, 1.0), (7, 1.0)] {
        store.set_number(sheet, row, 0, value, 0);
    }
    store.commit_sources();
    store.restore_unsaved_cells();

    assert_eq!(store.unsaved_cells(handle), before);
    // Each cell still belongs to the edit that the host is saving.
    store.acknowledge_revision(first);
    assert_eq!(store.unsaved_cells(handle), [(6, 1)].into());
    assert_eq!(store.get_cell(sheet, 5, 0).num, 50.0);
}

#[test]
fn edits_taken_back_together_leave_what_was_unsaved_before_the_first() {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(1, 4, 0, 1 << 20, 4).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    let handle = SheetHandle::from_raw(sheet);
    let write = |store: &mut CellStore, row| {
        store.begin_mutation();
        store.set_number(sheet, row, 0, 1.0, 0);
        store.commit_sources();
    };
    write(&mut store, 0);
    let before = store.unsaved_cells(handle);

    store.keep_unsaved_cells();
    store.keep_unsaved_cells();
    write(&mut store, 1);
    store.forget_unsaved_cells();
    let after_first = store.unsaved_cells(handle);
    store.keep_unsaved_cells();
    write(&mut store, 2);
    store.restore_unsaved_cells();
    assert_eq!(store.unsaved_cells(handle), after_first);
    store.restore_unsaved_cells();

    assert_eq!(store.unsaved_cells(handle), before);
}

#[test]
fn the_limit_holds_after_many_rollbacks() {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(1, 40, 0, 1 << 20, 4).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    for row in 0..40 {
        store.set_number(sheet, row, 0, 1.0, 0);
    }
    store.commit_sources();
    let clear = |store: &mut CellStore, count: usize| {
        store.begin_mutation();
        let is_done = store.clear_range(sheet, 0, 0, count - 1, 0, true, true);
        store.commit_sources();
        is_done
    };

    for round in 0..1_000 {
        // A refused edit with one operation has nothing to keep.
        if round % 2 == 0 {
            store.keep_unsaved_cells();
        }
        store.begin_rollback();
        if round % 2 == 0 {
            assert!(store.clear_range(sheet, 0, 0, 9, 0, true, true));
        }
        store.commit_sources();
        store.restore_unsaved_cells();
    }

    assert!(!clear(&mut store, 5));
    assert!(clear(&mut store, 4));
}
