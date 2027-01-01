//! Moves of cells together with the tables, merges and notes on them.

use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{
    from_json, Change, EditPart, MadeBy, MoveChange, ObjectChange, ObjectChanges, ObjectId,
    ObjectKey, ObjectScope, ObjectType, SheetId,
};

use super::tests::{everything, shift_on};
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::made_changes::tests::at;
use crate::store::edits::whole_store::whole_store;
use crate::store::objects::REFUSED_BY_OBJECT;
use crate::store::CellStore;

const OBJECTS: &str = r#"[
    {"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A2:B5","columns":[
        {"id":"c1","name":"Item"},{"id":"c2","name":"Amount"}]}},
    {"type":"table","sheetId":"s1","put":{"id":"t2","name":"Costs","area":"D2:E5","columns":[
        {"id":"c1","name":"Kind"},{"id":"c2","name":"Sum"}]}},
    {"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A9:B10"}},
    {"type":"note","sheetId":"s1","put":{"id":"n1","cell":"D4","text":"first"}}
]"#;

fn two_tables() -> CellStore {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(8, 14);
        store.set_sheet_name(sheet, id, name);
    }
    store.begin_mutation();
    for row in 0..14 {
        for column in 0..8 {
            store.set_string(0, row, column, &format!("{row} {column}"), 0);
        }
    }
    for (column, name) in [(0, "Item"), (1, "Amount"), (3, "Kind"), (4, "Sum")] {
        store.set_string(0, 1, column, name, 0);
    }
    store.set_formula(0, 12, 6, "=A3&D4", 0);
    store.commit_sources();

    let changed = store.change_objects(OBJECTS);
    assert!(changed.starts_with(r#"{"changed""#), "{changed}");
    store
}

fn seen(store: &CellStore) -> Vec<String> {
    let tables = [0, 1].map(|sheet| format!("{:?}", store.sheet_objects(sheet, "table")));
    everything(store).into_iter().chain(tables).collect()
}

fn move_row(from: u32, to: u32) -> Change {
    let row = Lines::new(Axis::Row, from, 1).unwrap();
    shift_on("s1", LineShift::Move(LineMove::new(row, to).unwrap()))
}

fn without_table(id: &str) -> Change {
    let key = ObjectKey {
        scope: ObjectScope::Sheet(SheetId::new("s1").unwrap()),
        object_type: ObjectType::Table,
        id: ObjectId::new(id).unwrap(),
    };
    let removed = ObjectChanges::new(vec![ObjectChange::Remove(key)]).unwrap();
    Change::Document(removed.into())
}

/// Two columns, down to the last row of the first table, onto the second one.
fn cut_onto_the_other(first_row: usize, first_column: usize) -> Change {
    let source = Area::new(at(first_row, first_column), at(4, first_column + 1));
    let cut = Cut::new(source, at(first_row, 3)).unwrap();
    Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(cut),
    })
}

#[test]
fn edits_that_move_objects_are_undone_redone_and_taken_back_whole() {
    let merged_rows = Lines::new(Axis::Row, 8, 2).unwrap();
    let across_frozen_lines = LineMove::new(merged_rows, 11).unwrap();
    for edit in [
        vec![move_row(11, 3)],
        // The second table goes with it.
        vec![cut_onto_the_other(1, 0)],
        // Half of the first table's data. The cut back needs the objects behind it.
        vec![cut_onto_the_other(2, 1), without_table("t2")],
        vec![shift_on("s1", LineShift::Move(across_frozen_lines))],
    ] {
        let mut store = two_tables();
        store.set_frozen_lines(0, 9, 0);
        let (before, whole) = (seen(&store), whole_store(&store));

        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        steps.make_confirmed(&edit).unwrap();
        steps.take_back();
        assert_eq!(whole_store(&store), whole);

        let undo = store.make_confirmed(&edit).unwrap().undo;
        let after = seen(&store);
        assert_ne!(after, before);
        let redo = store.make_undo(&undo).unwrap().undo;
        assert_eq!(seen(&store), before);
        store.make_undo(&redo).unwrap();
        assert_eq!(seen(&store), after);
    }
}

/// A cut splits the rule into two equal ones, because its formula names the row. The way back
/// removes the second one, so taking the cut back may not join them first.
#[test]
fn a_cut_that_splits_a_rule_is_taken_back_whole() {
    const RULE: &str = r#"[{"type":"conditionalFormat","sheetId":"s1","put":{"id":"o9",
        "areas":["B2:D5"],"priority":1,"condition":{"formula":"=$A1>3"}}}]"#;
    let cut = Cut::new(Area::new(at(0, 0), at(2, 1)), at(1, 1)).unwrap();
    let edit = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(cut),
    });
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 14);
    store.set_sheet_name(sheet, "s1", "Data");
    let rule = from_json::<ObjectChanges>(RULE).unwrap();
    store
        .make_confirmed(&[Change::Document(rule.into())])
        .unwrap();
    let whole = whole_store(&store);

    for made_by in [MadeBy::ThisPerson, MadeBy::Undo, MadeBy::Peer] {
        let mut steps = store.changes_in_steps(WholeEdit::MadeBefore);
        let parts = EditPart::of_edit([edit.clone()]).into_iter();
        steps
            .make_all(parts.map(|part| (part, made_by)).collect())
            .unwrap();
        steps.take_back();

        assert_eq!(whole_store(&store), whole, "{made_by:?}");
    }
}

#[test]
fn a_merge_gives_way_to_a_table_that_somebody_else_made() {
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t3","name":"New","area":"A9:B12",
        "columns":[{"id":"c1","name":"One"},{"id":"c2","name":"Two"}]}}]"#;
    let mut store = two_tables();
    assert!(store.change_objects(table).contains("refused"));

    let theirs = from_json::<ObjectChanges>(table).unwrap();
    let made = store.make_confirmed(&[Change::Document(theirs.into())]);
    assert!(made.is_ok());
}

#[test]
fn only_an_undo_takes_a_row_out_of_a_table_and_never_its_first_or_last_one() {
    let mut store = two_tables();
    store.make_confirmed(&[move_row(11, 3)]).unwrap();
    let status = store.move_rows(0, 3, 1, 11, MadeBy::ThisPerson);
    assert_eq!(status, REFUSED_BY_OBJECT);

    // Someone makes a table around the row after it was moved.
    for area in ["A7:B9", "A6:B7"] {
        let mut store = two_tables();
        let undo = store.make_confirmed(&[move_row(11, 6)]).unwrap().undo;
        let json = format!(
            r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t3","name":"New","area":"{area}",
            "columns":[{{"id":"c1","name":"One"}},{{"id":"c2","name":"Two"}}]}}}}]"#
        );
        let table = from_json::<ObjectChanges>(&json).unwrap();
        store
            .make_confirmed(&[Change::Document(table.into())])
            .unwrap();

        let whole = whole_store(&store);
        assert!(store.make_undo(&undo).is_err(), "{area}");
        assert_eq!(whole_store(&store), whole);
    }
}
