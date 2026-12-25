use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Row, Shift};
use sheetwrite_document::{GroupDepth, HeightInPoints, HeightSource, ObjectChanges};
use sheetwrite_document::{RowHeight, RowSettings};

use crate::sheet_handle::SheetHandle;
use crate::store::objects::{NotMoved, ObjectMove, REFUSED_BY_OBJECT};
use crate::store::CellStore;
use crate::tests::support::{freeze, hide_rows, number, string, test_clock};
use sheetwrite_document::MadeBy;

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

impl CellStore {
    pub(super) fn move_only_objects(
        &mut self,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
    ) -> bool {
        self.move_with_objects(sheets, cells, MadeBy::ThisPerson, |_, _| Some(()))
            .is_ok()
    }
}

#[test]
fn objects_follow_an_edit_and_its_undo() {
    let (mut store, [sheet, _]) = store_with_a_note();
    assert!(store.move_only_objects([sheet; 2], ObjectMove::Shift(remove_rows(2, 1))));
    assert_eq!(notes(&store, sheet), "[]");

    // The engine's answer after a move: moving back doesn't bring the note.
    let undo = put_note("s1", 2);
    let answer = format!(
        r#"{{"changed":[{{"type":"note","sheetId":"s1"}}],"undo":{undo},"afterMovingBack":[{{"type":"note","sheetId":"s1","remove":"n1"}}]}}"#
    );
    assert_eq!(store.take_moved_objects(), Some(answer));
    assert_eq!(store.take_moved_objects(), None);

    assert!(store.move_only_objects([sheet; 2], ObjectMove::Shift(remove_rows(2, 1).reversed())));
    store.change_objects(&undo);
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
}

#[test]
fn a_refused_edit_says_why_and_changes_nothing() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let merge = r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A5:A6"}}]"#;
    store.change_objects(merge);

    let cut = Cut::new(Area::new(cell(5, 0), cell(5, 0)), cell(9, 0)).unwrap();
    assert!(!store.move_only_objects([sheet; 2], ObjectMove::Shift(Shift::Cut(cut))));

    let refusal = r#"{"refused":{"code":"tears-merge","type":"merge","sheetId":"s1","id":"m1"}}"#;
    assert_eq!(store.take_moved_objects().as_deref(), Some(refusal));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
}

#[test]
fn objects_go_back_when_their_cells_could_not_move() {
    let (mut store, [sheet, other]) = store_with_a_note();
    let cut = Cut::new(Area::new(cell(2, 0), cell(2, 0)), cell(7, 0)).unwrap();
    let alone = ObjectChanges::default();
    let cells = ObjectMove::Cut(cut, &alone);
    let moved: Result<(), _> =
        store.move_with_objects([sheet, other], cells, MadeBy::ThisPerson, |moving, _| {
            assert_eq!(notes(moving, other), format!("[{}]", note(7)));
            None
        });
    assert!(matches!(moved, Err(NotMoved::NoRoom)));
    assert_eq!(notes(&store, sheet), format!("[{}]", note(2)));
    assert_eq!(notes(&store, other), "[]");
    assert_eq!(store.take_moved_objects(), None);
}

/// `A1` spills three rows down.
#[test]
fn a_spill_gives_way_to_a_merge_that_comes_moves_and_goes() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(5, 20);
    assert!(store.set_sheet_name(sheet, "s1", "Data"));
    store.set_formula(sheet, 0, 0, "=SEQUENCE(3)", 0);

    let calculated = |store: &mut CellStore| {
        store.commit_sources();
        string(store, sheet, 0, 0).unwrap_or_else(|| {
            let numbers = [0, 1, 2].map(|row| number(store, sheet, row, 0).to_string());
            numbers.join(" ")
        })
    };
    let change = |store: &mut CellStore, change: &str| {
        let answer =
            store.change_objects(&format!(r#"[{{"type":"merge","sheetId":"s1",{change}}}]"#));
        assert!(!answer.contains("refused"), "{answer}");
        calculated(store)
    };
    let put = |area: &str| format!(r#""put":{{"id":"m","area":"{area}"}}"#);

    assert_eq!(calculated(&mut store), "1 2 3");
    assert_eq!(change(&mut store, &put("A3:B4")), "#SPILL!");
    assert_eq!(change(&mut store, &put("B3:C4")), "1 2 3", "beside it");
    assert_eq!(change(&mut store, &put("A2:B2")), "#SPILL!");

    assert!(store.add_rows(sheet, 1, 2).is_some());
    assert_eq!(calculated(&mut store), "1 2 3", "moved down to A4:B4");

    let handle = SheetHandle::from_raw(sheet);
    let cut = Cut::new(Area::new(cell(3, 0), cell(3, 1)), cell(1, 0)).unwrap();
    let alone = ObjectChanges::default();
    assert!(store.move_only_objects([handle; 2], ObjectMove::Cut(cut, &alone)));
    assert_eq!(calculated(&mut store), "#SPILL!", "pasted into it");

    assert_eq!(change(&mut store, r#""remove":"m""#), "1 2 3");
}

#[test]
fn notes_follow_a_sort() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let rows = Area::new(cell(1, 0), cell(3, 1));
    assert!(store.move_only_objects([sheet; 2], ObjectMove::Sort(rows, &[1, 2, 0])));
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
fn objects_and_settings_move_to_another_instance_of_the_engine() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let german = r#"[{"firstIndex":3,"lastIndex":3,"settings":{"numberLocale":"de-DE"}}]"#;
    assert!(store.change_columns(sheet.raw(), german).unwrap());
    freeze(&mut store, "s1", 2, 1);
    let mut other =
        CellStore::read_memory_state(test_clock(), &store.export_memory_state()).unwrap();
    assert_eq!(notes(&other, sheet), format!("[{}]", note(2)));
    let settings = other.objects.settings_as_transfer();
    assert_eq!(settings, store.objects.settings_as_transfer());
    for kept in ["de-DE", r#""rowCount":2"#] {
        assert!(settings[0].1.contains(kept), "{settings:?}");
    }

    assert!(other.move_only_objects([sheet; 2], ObjectMove::Shift(remove_rows(0, 1))));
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
        store.move_rows(raw, 6, 1, 10, MadeBy::ThisPerson),
        store.permute_rows(raw, 5, 0, 1, &[1, 0], false),
        store.move_cells(raw, 6, 0, 1, 1, raw, 10, 0, false),
    ];
    assert_eq!(refused, [REFUSED_BY_OBJECT; 3]);
    assert_eq!(store.get_cell(raw, 6, 0).num(), 8.0);

    assert_eq!(store.move_rows(raw, 3, 1, 0, MadeBy::ThisPerson), 0);
    assert_eq!(notes(&store, sheet), format!("[{}]", note(0)));
    assert_eq!(store.get_cell(raw, 0, 0).num(), 7.0);
}

#[test]
fn a_merge_never_moves_across_the_frozen_rows() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let raw = sheet.raw();
    store.change_objects(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A5:A6"}}]"#);
    freeze(&mut store, "s1", 2, 0);

    assert_eq!(
        store.move_rows(raw, 4, 2, 1, MadeBy::ThisPerson),
        REFUSED_BY_OBJECT
    );
    assert_eq!(store.move_rows(raw, 4, 2, 0, MadeBy::ThisPerson), 0);

    // The merge comes to rest at the old edge, but the edge moves up as well.
    freeze(&mut store, "s1", 1, 0);
    assert!(store.add_rows(raw, 0, 2).is_some());
    freeze(&mut store, "s1", 3, 0);
    assert!(store.remove_rows(raw, 0, 1).is_some());
}

#[test]
fn rows_come_as_runs_of_the_window_that_is_asked_for() {
    let (mut store, [sheet, _]) = store_with_a_note();
    let rows = r#"[{"firstIndex":2,"lastIndex":5,"settings":{"height":{"points":30,"source":"set"}}},
        {"firstIndex":7,"lastIndex":8,"settings":{"isHidden":true,"groupDepth":2}},
        {"firstIndex":9,"lastIndex":9,"settings":{"hasCollapsedGroup":true}}]"#;
    let answer = store.change_objects(&format!(
        r#"[{{"type":"settings","sheetId":"s1","put":{{"rows":{rows}}}}}]"#
    ));
    assert!(answer.starts_with(r#"{"changed""#), "{answer}");

    let tall = RowSettings {
        height: Some(RowHeight {
            points: HeightInPoints::new(30.0).unwrap(),
            source: HeightSource::Set,
        }),
        ..RowSettings::default()
    };
    let hidden = RowSettings {
        is_hidden: true,
        group_depth: GroupDepth::new(2),
        ..RowSettings::default()
    };
    let beside = RowSettings {
        has_collapsed_group: true,
        ..RowSettings::default()
    };

    let own = &store.sheet_settings(sheet.raw()).unwrap().rows;
    let lines = |first, last| Lines::between(Axis::Row, first, last).unwrap();
    let last_row = Axis::Row.length() - 1;
    let whole: Vec<_> = own.iter_in(lines(0, last_row)).collect();
    assert_eq!(
        whole,
        [
            (lines(2, 5), &tall),
            (lines(7, 8), &hidden),
            (lines(9, 9), &beside)
        ]
    );

    // Cut at the window's ends.
    let window: Vec<_> = own.iter_in(lines(5, 7)).collect();
    assert_eq!(window, [(lines(5, 5), &tall), (lines(7, 7), &hidden)]);
    assert_eq!(own.iter_in(lines(10, last_row)).count(), 0);
}

#[test]
fn the_answer_of_a_move_names_the_settings_that_moved_and_those_that_are_gone() {
    let (mut store, [sheet, _]) = store_with_a_note();
    hide_rows(&mut store, sheet.raw(), 12, 13);

    assert!(store.remove_rows(sheet.raw(), 13, 1).is_some());
    let answer = store.take_moved_objects().unwrap();
    assert!(
        answer.contains(r#"{"type":"settings","sheetId":"s1"}"#),
        "{answer}"
    );
    let undo = answer.split_once(r#""undo":"#).unwrap().1;
    let gone =
        r#"[{"type":"settings","sheetId":"s1","put":{"rows":[{"firstIndex":13,"lastIndex":13,"#;
    assert!(undo.starts_with(gone), "{answer}");

    // Whole rows take their settings to the other sheet, which had none.
    let whole = Lines::new(Axis::Column, 0, Axis::Column.length()).unwrap();
    let rows = Lines::new(Axis::Row, 12, 1).unwrap();
    let source = Area::new(CellPos::A1, CellPos::A1)
        .with_lines(whole)
        .with_lines(rows);
    let cut = ObjectMove::Cut(
        Cut::new(source, cell(0, 0)).unwrap(),
        &ObjectChanges::default(),
    );
    assert!(store.move_only_objects([sheet, SheetHandle::from_raw(1)], cut));
    let moved = store.take_moved_objects().unwrap();
    for id in ["s1", "s2"] {
        let named = format!(r#"{{"type":"settings","sheetId":"{id}"}}"#);
        assert!(moved.contains(&named), "{moved}");
    }

    // Nothing on a sheet without settings has moved.
    assert!(store
        .change_objects(
            r#"[{"type":"settings","sheetId":"s2","put":{"rows":[
        {"firstIndex":0,"lastIndex":0,"settings":{"isHidden":false}}]}}]"#
        )
        .contains("undo"));
    assert!(store.add_rows(1, 0, 1).is_some());
    assert_eq!(store.take_moved_objects(), None);
}

#[test]
fn a_sheet_with_the_id_of_a_removed_one_has_none_of_its_settings() {
    let (mut store, [_, other]) = store_with_a_note();
    hide_rows(&mut store, other.raw(), 3, 4);
    assert!(store.remove_sheet(other.raw()));

    let again = store.add_sheet(5, 20);
    assert!(store.set_sheet_name(again, "s2", "Other"));
    assert!(store.sheet_settings(again).is_none());
}
