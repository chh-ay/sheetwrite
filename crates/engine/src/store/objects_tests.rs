use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Row, Shift};

use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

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
    format!(r#"{{"id":"n1","cell":{{"rowIndex":{row},"columnIndex":0}},"text":"a"}}"#)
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
    assert!(store.objects_follow_shift(sheet, remove_rows(2, 1), ""));
    assert_eq!(notes(&store, sheet), "[]");

    let answer = store.take_moved_objects().unwrap();
    let undo = answer.split_once(r#""undo":"#).unwrap().1;
    let undo = undo.strip_suffix('}').unwrap();
    assert_eq!(undo, put_note("s1", 2));
    assert_eq!(store.take_moved_objects(), None);

    let Shift::Lines(removed) = remove_rows(2, 1) else {
        panic!("rows are removed");
    };
    assert!(store.objects_follow_shift(sheet, Shift::Lines(removed.reversed()), undo));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
}

#[test]
fn a_refused_edit_says_why_and_changes_nothing() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let second_note = put_note("s1", 1).replace("n1", "n2");
    assert!(!store.objects_follow_shift(sheet, remove_rows(0, 1), &second_note));

    let refusal = r#"{"refused":{"code":"cell-has-note","type":"note","sheetId":"s1","id":"n1"}}"#;
    assert_eq!(store.take_moved_objects().as_deref(), Some(refusal));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
}

#[test]
fn objects_go_back_when_their_cells_could_not_move() {
    let (mut store, [sheet, other]) = store_with_a_note();
    let cut = Cut::new(Area::new(cell(2, 0), cell(2, 0)), cell(7, 0)).unwrap();
    assert!(store.objects_follow_cut([sheet, other], cut, ""));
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
    assert!(store.objects_follow_sort(sheet, rows, &[1, 2, 0], ""));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(1)));
}

#[test]
fn a_removed_sheet_takes_its_objects_along_until_it_comes_back() {
    let (mut store, [sheet, _]) = store_with_a_note();
    assert!(store.remove_sheet(sheet.raw()));
    assert_eq!(store.sheet_objects(sheet.raw(), "note"), None);

    let answer = store.take_moved_objects().unwrap();
    assert!(answer.ends_with(&format!(r#""undo":{}}}"#, put_note("s1", 2))));
}

#[test]
fn objects_move_to_another_instance_of_the_engine() {
    let (store, [sheet, _]) = store_with_a_note();
    let mut other = CellStore::read_memory_state(&store.export_memory_state()).unwrap();
    assert_eq!(notes(&other, sheet), format!("[{}]", note(2)));

    assert!(other.objects_follow_shift(sheet, remove_rows(0, 1), ""));
    assert_eq!(notes(&other, sheet), format!("[{}]", note(1)));
}
