use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Row, Shift};

use crate::sheet_handle::SheetHandle;
use crate::store::objects::{ObjectMove, REFUSED_BY_OBJECT};
use crate::store::CellStore;
use crate::tests::support::test_clock;
use crate::types::KIND_STRING;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// A note on `A3` of the first of two sheets.
fn store_with_a_note() -> (CellStore, [SheetHandle; 2]) {
    let mut store = CellStore::new();
    let sheets = [("s1", "Data"), ("s2", "Other")].map(|(id, name)| {
        let sheet = store.add_sheet(5, 20);
        assert!(store.set_sheet_name(sheet, id, name));
        SheetHandle::from_raw(sheet)
    });

    let answer = store.change_objects(&put_note("s1", 2));
    assert_eq!(
        answer,
        r#"{"changed":[{"type":"note","sheetId":"s1"}],"undo":[{"type":"note","sheetId":"s1","remove":"n1"}]}"#
    );

    (store, sheets)
}

fn put_note(sheet_id: &str, row: u32) -> String {
    format!(
        r#"[{{"type":"note","sheetId":"{sheet_id}","put":{}}}]"#,
        note(row)
    )
}

fn note(row: u32) -> String {
    format!(r#"{{"id":"n1","cell":"A{}","text":"a"}}"#, row + 1)
}

fn notes(store: &CellStore, sheet: SheetHandle) -> String {
    store.sheet_objects(sheet.raw(), "note").unwrap()
}

fn remove_rows(first: u32, count: u32) -> Shift {
    Shift::Lines(LineShift::Remove(
        Lines::new(Axis::Row, first, count).unwrap(),
    ))
}

#[test]
fn objects_follow_an_edit_and_its_undo() {
    let (mut store, [sheet, _]) = store_with_a_note();
    assert!(store.objects_follow([sheet; 2], ObjectMove::Shift(remove_rows(2, 1))));
    assert_eq!(notes(&store, sheet), "[]");

    // The engine's answer after a move: moving back doesn't bring the note.
    let undo = put_note("s1", 2);
    let answer = format!(
        r#"{{"changed":[{{"type":"note","sheetId":"s1"}}],"undo":{undo},"afterMovingBack":[{{"type":"note","sheetId":"s1","remove":"n1"}}]}}"#
    );
    assert_eq!(store.take_moved_objects(), Some(answer));
    assert_eq!(store.take_moved_objects(), None);

    assert!(store.objects_follow([sheet; 2], ObjectMove::Shift(remove_rows(2, 1).reversed())));
    store.change_objects(&undo);
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
}

#[test]
fn a_refused_edit_says_why_and_changes_nothing() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let merge = r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A5:A6"}}]"#;
    store.change_objects(merge);

    let cut = Cut::new(Area::new(cell(5, 0), cell(5, 0)), cell(9, 0)).unwrap();
    assert!(!store.objects_follow([sheet; 2], ObjectMove::Shift(Shift::Cut(cut))));

    let refusal = r#"{"refused":{"code":"tears-merge","type":"merge","sheetId":"s1","id":"m1"}}"#;
    assert_eq!(store.take_moved_objects().as_deref(), Some(refusal));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
}

#[test]
fn objects_go_back_when_their_cells_could_not_move() {
    let (mut store, [sheet, other]) = store_with_a_note();
    let cut = Cut::new(Area::new(cell(2, 0), cell(2, 0)), cell(7, 0)).unwrap();
    assert!(store.objects_follow([sheet, other], ObjectMove::Cut(cut)));
    assert_eq!(notes(&store, other), format!("[{}]", note(7)));

    store.take_back_objects();
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
    assert_eq!(notes(&store, other), "[]");
    assert_eq!(store.take_moved_objects(), None);
}

#[test]
fn notes_follow_a_sort() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let rows = Area::new(cell(1, 0), cell(3, 1));
    assert!(store.objects_follow([sheet; 2], ObjectMove::Sort(rows, &[1, 2, 0])));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(1)));
}

#[test]
fn a_removed_sheet_takes_its_objects_along_until_it_comes_back() {
    let (mut store, [sheet, _]) = store_with_a_note();
    assert!(store.remove_sheet(sheet.raw()));
    assert_eq!(store.sheet_objects(sheet.raw(), "note"), None);

    let answer = store.take_moved_objects().unwrap();
    assert!(answer.contains(&format!(r#""undo":{},"#, put_note("s1", 2))));
}

#[test]
fn objects_move_to_another_instance_of_the_engine() {
    let (store, [sheet, _]) = store_with_a_note();
    let mut other =
        CellStore::read_memory_state(test_clock(), &store.export_memory_state()).unwrap();
    assert_eq!(notes(&other, sheet), format!("[{}]", note(2)));

    assert!(other.objects_follow([sheet; 2], ObjectMove::Shift(remove_rows(0, 1))));
    assert_eq!(notes(&other, sheet), format!("[{}]", note(1)));
}

/// The exports themselves: an edit moves cells and objects, or neither.
#[test]
fn cells_and_objects_move_together_or_not_at_all() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let raw = sheet.raw();
    store.change_objects(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A5:A6"}}]"#);
    store.set_number(raw, 2, 0, 7.0, 0);
    store.set_number(raw, 5, 0, 8.0, 0);

    assert!(store.add_rows(raw, 0, 1).is_some());
    assert_eq!(notes(&store, sheet), format!("[{}]", note(3)));

    // Row 7 is the second row of the merge.
    let refused = [
        store.move_rows(raw, 6, 1, 10),
        store.permute_rows(raw, 5, 0, 1, &[1, 0]),
        store.move_cells(raw, 6, 0, 1, 1, raw, 10, 0, false),
    ];
    assert_eq!(refused, [REFUSED_BY_OBJECT; 3]);
    assert_eq!(store.get_cell(raw, 6, 0).num(), 8.0);

    assert_eq!(store.move_rows(raw, 3, 1, 0), 0);
    assert_eq!(notes(&store, sheet), format!("[{}]", note(0)));
    assert_eq!(store.get_cell(raw, 0, 0).num(), 7.0);
}

#[test]
fn a_merge_never_moves_across_the_frozen_rows() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let raw = sheet.raw();
    store.change_objects(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A5:A6"}}]"#);
    store.set_frozen_lines(raw, 2, 0);

    assert_eq!(store.move_rows(raw, 4, 2, 1), REFUSED_BY_OBJECT);
    assert_eq!(store.move_rows(raw, 4, 2, 0), 0);

    // The merge comes to rest at the old edge, but the edge moves up as well.
    store.set_frozen_lines(raw, 1, 0);
    assert!(store.add_rows(raw, 0, 2).is_some());
    store.set_frozen_lines(raw, 3, 0);
    assert!(store.remove_rows(raw, 0, 1).is_some());
}

/// A text `5` in `A1:A6` whose warning is ignored in `A2:A5`.
fn store_with_ignored_warnings() -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(5, 20);
    assert!(store.set_sheet_name(sheet, "s1", "Data"));
    for row in 0..6 {
        store.set_string(sheet, row, 0, "5", 0);
    }

    store.commit_sources();
    store.change_objects(r#"[{"type":"ignoredWarnings","sheetId":"s1","put":{"id":"numberAsText","areas":["A2:A5"]}}]"#);
    assert_eq!(marks(&store), "3....3");
    store
}

/// The warnings of `A1:A6`, a dot for none.
fn marks(store: &CellStore) -> String {
    let warnings = store
        .get_warnings(0, &[0, 1, 2, 3, 4, 5], &[0], u32::MAX)
        .unwrap();
    let mark = |number: u8| {
        if number == 0 {
            ".".to_owned()
        } else {
            number.to_string()
        }
    };
    warnings.into_iter().map(mark).collect()
}

fn edited(edit: impl FnOnce(&mut CellStore)) -> CellStore {
    let mut store = store_with_ignored_warnings();
    store.begin_mutation();
    edit(&mut store);
    store.commit_sources();
    store
}

#[test]
fn a_warning_is_ignored_until_its_cell_gets_content() {
    let typed_again = edited(|store| store.set_string(0, 2, 0, "5", 0));
    assert_eq!(marks(&typed_again), "3.3..3");

    let cleared = edited(|store| {
        assert!(store.clear_range(0, 1, 0, 3, 0, true, false));
        store.set_string(0, 3, 0, "6", 0);
    });
    assert_eq!(marks(&cleared), "3..3.3");

    let formats_cleared = edited(|store| assert!(store.clear_range(0, 1, 0, 3, 0, false, true)));
    assert_eq!(marks(&formats_cleared), "3....3");

    let scattered = edited(|store| {
        let status = store.set_sparse_block(
            0,
            1,
            0,
            4,
            1,
            &[0, 3],
            &[KIND_STRING; 2],
            &[0.0, 0.0],
            b"78",
            &[0, 1, 2],
            &[0, 0],
            &[],
            Vec::new(),
        );
        assert_eq!(status, 0);
    });
    assert_eq!(marks(&scattered), "33..33");
}

/// The changes in an answer about ended ignoring.
fn undo_of(answer: &str) -> &str {
    let (_, undo) = answer.split_once(r#""undo":"#).unwrap();
    undo.strip_suffix('}').unwrap()
}

#[test]
fn undo_ignores_again_what_new_content_ended() {
    let mut store = edited(|store| {
        store.set_string(0, 1, 0, "6", 0);
        assert!(store.add_rows(0, 0, 1).is_some());
        store.set_string(0, 5, 0, "6", 0);
    });
    assert_eq!(
        marks(&store),
        ".33..3",
        "each cell counts where it was when it was written"
    );

    let answer = store.take_ended_ignoring().unwrap();
    assert_eq!(store.take_ended_ignoring(), None);

    store.begin_mutation();
    store.set_string(0, 5, 0, "5", 0);
    assert!(store.remove_rows(0, 0, 1).is_some());
    store.set_string(0, 1, 0, "5", 0);
    store.change_objects(undo_of(&answer));
    store.commit_sources();
    assert_eq!(marks(&store), "3....3");
}

#[test]
fn the_edit_of_another_person_ends_the_ignoring() {
    let mut store = store_with_ignored_warnings();
    store.begin_remote_load();
    store.set_string(0, 2, 0, "5", 0);
    store.commit_sources();
    assert_eq!(marks(&store), "3.3..3");
}

#[test]
fn a_page_that_loads_ends_no_ignoring() {
    let mut store = store_with_ignored_warnings();
    store.begin_page_load();
    store.set_string(0, 2, 0, "5", 0);
    store.commit_sources();
    assert_eq!(marks(&store), "3....3");
}

#[test]
fn another_instance_of_the_engine_ends_the_ignoring_too() {
    let store = store_with_ignored_warnings();
    let mut other =
        CellStore::read_memory_state(test_clock(), &store.export_memory_state()).unwrap();
    other.set_string(0, 2, 0, "5", 0);
    other.commit_sources();
    assert_eq!(marks(&other), "3.3..3");
}
