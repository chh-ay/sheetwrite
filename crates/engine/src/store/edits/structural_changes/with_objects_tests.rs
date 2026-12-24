//! Moves of cells together with the tables, merges and notes on them.

use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{
    from_json, Change, ChangeRefusal, MadeBy, ObjectChange, ObjectChanges, ObjectId, ObjectKey,
    ObjectScope, ObjectType, RowOrder, RowSort, SheetArea, SheetId, Undo,
};

use super::tests::{everything, random_line_shift, random_sort_or_cut, shift_on};
use crate::store::edits::made_changes::tests::{at, Random};
use crate::store::edits::whole_store::whole_store;
use crate::store::objects::REFUSED_BY_OBJECT;
use crate::store::CellStore;

const STORIES: u64 = 2_000;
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

/// The first table onto the second one.
fn cut_onto_the_other() -> Change {
    let cut = Cut::new(Area::new(at(1, 0), at(4, 1)), at(1, 3)).unwrap();
    Change::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(cut),
    }
}

#[test]
fn a_row_that_was_moved_into_a_table_leaves_it_only_by_undo() {
    let mut store = two_tables();
    let before = seen(&store);
    let made = store.make_changes(&[move_row(11, 3)]).unwrap();
    let after = seen(&store);

    let by_user = store.make_changes(&[move_row(3, 11)]);
    assert!(
        matches!(by_user, Err(ChangeRefusal::Document(_))),
        "{by_user:?}"
    );
    assert_eq!(seen(&store), after);

    let redo = store.make_undo(&made.undo).unwrap().undo;
    assert_eq!(seen(&store), before);
    store.make_undo(&redo).unwrap();
    assert_eq!(seen(&store), after);
}

#[test]
fn a_table_is_cut_onto_another_one_only_together_with_its_removal() {
    let mut store = two_tables();
    let before = seen(&store);
    let whole = whole_store(&store);

    let alone = store.make_changes(&[cut_onto_the_other()]);
    assert!(
        matches!(alone, Err(ChangeRefusal::Document(_))),
        "{alone:?}"
    );
    assert_eq!(whole_store(&store), whole);

    let edit = [cut_onto_the_other(), without_table("t2")];
    let mut steps = store.changes_in_steps();
    steps.make(&edit).unwrap();
    steps.take_back();
    assert_eq!(whole_store(&store), whole);

    let undo = store.make_changes(&edit).unwrap().undo;
    let after = seen(&store);
    assert_ne!(after, before);
    let redo = store.make_undo(&undo).unwrap().undo;
    assert_eq!(seen(&store), before);
    store.make_undo(&redo).unwrap();
    assert_eq!(seen(&store), after);
}

/// The grid still moves rows without an edit in steps. An undo that moves nothing leaves
/// nothing behind for it.
#[test]
fn a_move_after_an_undo_is_the_users_own() {
    let mut store = two_tables();
    let undo = store.make_changes(&[move_row(3, 3)]).unwrap().undo;
    store.make_undo(&undo).unwrap();

    store.begin_mutation();
    let status = store.move_rows(0, 3, 1, 11, MadeBy::ThisPerson);
    assert_eq!(status, REFUSED_BY_OBJECT, "it leaves its table");
}

#[test]
fn objects_behind_a_move_to_the_same_place_change_too() {
    let mut store = two_tables();
    let before = seen(&store);
    let edit = [move_row(3, 3), without_table("t2")];

    let undo = store.make_changes(&edit).unwrap().undo;
    let left = store.sheet_objects(0, "table").unwrap();
    assert!(!left.contains("Costs"), "{left}");
    store.make_undo(&undo).unwrap();
    assert_eq!(seen(&store), before);
}

/// Two spills want F9. The one that is marked behind a cut elsewhere gets it.
#[test]
fn a_spill_that_is_marked_behind_a_cut_gets_its_cells() {
    let competing = || {
        let mut store = two_tables();
        for (row, column, formula) in [(6, 5, "=SEQUENCE(3,1)"), (8, 3, "=SEQUENCE(1,3)")] {
            store.begin_mutation();
            for (free_row, free_column) in [(7, 5), (8, 4), (8, 5)] {
                store.clear_cell(0, free_row, free_column, 0);
            }
            store.set_formula(0, row, column, formula, 0);
            store.commit_sources();
        }
        store
    };
    let cut = Change::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Cut(Cut::new(Area::new(at(12, 0), at(12, 0)), at(13, 7)).unwrap()),
    };
    let json = r#"[{"type":"spillHolder","sheetId":"s1","put":{"id":"h1","cell":"D9"}}]"#;
    let mark = Change::Document(from_json::<ObjectChanges>(json).unwrap().into());

    let (mut together, mut one_by_one) = (competing(), competing());
    one_by_one.make_changes(std::slice::from_ref(&cut)).unwrap();
    let without_mark = everything(&one_by_one);
    one_by_one
        .make_changes(std::slice::from_ref(&mark))
        .unwrap();
    assert_ne!(everything(&one_by_one), without_mark, "the mark decides");

    together.make_changes(&[cut, mark]).unwrap();
    assert_eq!(everything(&together), everything(&one_by_one));
}

fn merge_at(area: &str) -> Change {
    let json =
        format!(r#"[{{"type":"merge","sheetId":"s1","put":{{"id":"m1","area":"{area}"}}}}]"#);
    Change::Document(from_json::<ObjectChanges>(&json).unwrap().into())
}

/// The undo is the sort back and then the merge where it was. Sorting again would tear
/// that merge, but nobody does: the redo changes the merge first.
#[test]
fn a_merge_that_changed_before_a_sort_comes_back_after_the_sort_is_undone() {
    let mut store = two_tables();
    let before = seen(&store);
    let where_the_merge_was = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: Area::new(at(8, 0), at(10, 1)),
    };
    // The second row of the merge changes places with the row below it.
    let order = RowOrder::from_permutation(vec![0, 2, 1]).unwrap();
    let sort = Change::Permute(RowSort::new(&where_the_merge_was, order).unwrap());

    let undo = store
        .make_changes(&[merge_at("G9:H10"), sort])
        .unwrap()
        .undo;
    let after = seen(&store);
    let redo = store.make_undo(&undo).unwrap().undo;
    assert_eq!(seen(&store), before);
    store.make_undo(&redo).unwrap();
    assert_eq!(seen(&store), after);
}

fn random_objects(random: &mut Random) -> Option<Change> {
    match random.below(6) {
        0 => Some(without_table("t2")),
        1 => {
            let json =
                r#"[{"type":"note","sheetId":"s1","put":{"id":"n2","cell":"C3","text":"x"}}]"#;
            let note: ObjectChanges = from_json(json).unwrap();
            Some(Change::Document(note.into()))
        }
        2 => Some(merge_at(
            ["A9:B9", "B9:C10", "G2:H3", "C12:D13"][random.below(4)],
        )),
        _ => None,
    }
}

/// Moves with objects before and behind them. Neighbours in the undo can come from
/// different ones.
fn random_edit(random: &mut Random, store: &CellStore) -> Vec<Change> {
    let before = random_objects(random);
    let moved = match random.below(4) {
        0 => cut_onto_the_other(),
        1 => random_sort_or_cut(random, store),
        _ => shift_on("s1", random_line_shift(random, store, 0)),
    };
    let behind = random_objects(random);

    before.into_iter().chain([moved]).chain(behind).collect()
}

#[test]
fn tables_come_back_with_undo_and_when_an_edit_is_taken_back() {
    let (mut made_count, mut refused_count) = (0, 0);
    for seed in 1..=STORIES {
        let mut random = Random(seed);
        let mut store = two_tables();
        let mut states = vec![seen(&store)];
        let mut undos: Vec<Undo> = Vec::new();
        for _ in 0..4 {
            let edit = random_edit(&mut random, &store);
            let whole = whole_store(&store);
            let mut steps = store.changes_in_steps();
            let is_made = steps.make(&edit).is_ok();
            steps.take_back();
            assert_eq!(whole_store(&store), whole, "{edit:?} in story {seed}");

            if is_made {
                undos.push(store.make_changes(&edit).unwrap().undo);
                states.push(seen(&store));
                made_count += 1;
            } else {
                refused_count += 1;
            }
        }

        let mut redos = Vec::new();
        for (undo, before) in undos.iter().zip(&states).rev() {
            redos.push(store.make_undo(undo).unwrap().undo);
            assert_eq!(&seen(&store), before, "undo in story {seed}");
        }
        for (redo, after) in redos.iter().rev().zip(&states[1..]) {
            store.make_undo(redo).unwrap();
            assert_eq!(&seen(&store), after, "redo in story {seed}");
        }
    }

    assert!(made_count > 1_000, "{made_count}");
    assert!(refused_count > 100, "{refused_count}");
}
