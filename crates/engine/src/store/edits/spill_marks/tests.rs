use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    from_json, Change, MoveChange, NewIds, ObjectChanges, Opening, PassedEdit, SheetId, Undo,
};

use crate::eval::RandomSource;
use crate::store::edits::made_changes::tests::{block, cells, Content};
use crate::store::edits::tests::{apply, apply_with_ids};
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

#[derive(Clone, Copy)]
struct Entry {
    row: usize,
    column: usize,
    formula: &'static str,
}

/// Both want C3.
const WIDE: Entry = Entry {
    row: 2,
    column: 0,
    formula: "=SEQUENCE(1,3)",
};
const HIGH: Entry = Entry {
    row: 0,
    column: 2,
    formula: "=SEQUENCE(3)",
};

fn empty(seed: u64) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    store.random = RandomSource::from_state(seed);
    store
}

/// Makes the edit. Returns what others get of it, and its undo.
fn own_edit(store: &mut CellStore, entry: Entry) -> (Vec<Change>, Undo) {
    let Entry {
        row,
        column,
        formula,
    } = entry;
    let target = format!("Data!{}{}", ["A", "B", "C"][column], row + 1);
    let edit = format!(
        r#"[{{"action":"writeCells","target":"{target}","values":[[{{"formula":"{formula}"}}]]}}]"#
    );
    let new_ids = NewIds::new(Opening::new(store.random.next_unit().to_bits()));
    let made = apply_with_ids(store, &edit, &new_ids).1.unwrap().changes;

    let content = block(1, 1, &[Content::Formula(formula)], None);
    let sent = std::iter::once(cells((row, column), content));
    (sent.chain(made.added).collect(), made.undo)
}

fn mark_count(store: &CellStore) -> usize {
    let marks = store.sheet_objects(0, "spillHolder").unwrap();
    marks.matches("cell").count()
}

/// What is in the cell that both want, and in the last cell of each.
fn shown(store: &CellStore) -> [f64; 3] {
    [(2, 2), (2, 1), (1, 2)].map(|(row, column)| store.get_cell(0, row, column).num())
}

#[test]
fn the_spill_that_held_the_cells_keeps_them_for_everyone() {
    for (edits, expected, marks) in [
        ([HIGH, WIDE], [3.0, 0.0, 2.0], 0),
        ([WIDE, HIGH], [3.0, 2.0, 0.0], 1),
    ] {
        let (mut mine, mut theirs) = (empty(1), empty(2));
        let mut last_undo = None;
        for edit in edits {
            let (sent, undo) = own_edit(&mut mine, edit);
            theirs.make_confirmed(&sent).unwrap();
            last_undo = Some(undo);
        }
        assert_eq!([shown(&mine), shown(&theirs)], [expected; 2]);
        assert_eq!(mark_count(&theirs), marks);

        let redo = mine.make_undo(&last_undo.unwrap()).unwrap().undo;
        assert_eq!(mark_count(&mine), 0);
        mine.make_undo(&redo).unwrap();
        assert_eq!(shown(&mine), expected);

        // Nothing wants the cells of the first spill any more.
        let alone = Entry {
            formula: "=1",
            ..edits[1]
        };
        own_edit(&mut mine, alone);
        assert_eq!(mark_count(&mine), 0);
    }
}

/// With 1 in `A4`, `B1` has room. The redo also takes the mark of `B3` away.
#[test]
fn a_reader_of_a_spill_follows_it_when_a_redo_removes_a_mark() {
    for (reader, expected) in [("=MAX(B1#)", 1.0), ("=B1+1", 2.0)] {
        let mut store = empty(1);
        let edit = |cells: &[(&str, &str)]| {
            let writes = cells.iter().map(|(cell, content)| {
                format!(
                    r#"{{"action":"writeCells","target":"Data!{cell}","values":[[{content}]]}}"#
                )
            });
            format!("[{}]", writes.collect::<Vec<_>>().join(","))
        };
        let sheet = edit(&[
            ("A1", r#"{"formula":"=SEQUENCE(8)"}"#),
            ("B1", r#"{"formula":"=SEQUENCE(1+A8)"}"#),
            ("B3", r#"{"formula":"=SEQUENCE(1)"}"#),
            ("C1", &format!(r#"{{"formula":"{reader}"}}"#)),
        ]);
        apply(&mut store, &sheet).1.unwrap();
        let shows = |store: &CellStore| store.get_cell(0, 0, 2).num();

        let made = apply(&mut store, &edit(&[("A4", "1")])).1.unwrap();
        assert_eq!(shows(&store), expected, "{reader}");
        let redo = store.make_undo(&made.changes.undo).unwrap().undo;
        store.make_undo(&redo).unwrap();
        assert_eq!(shows(&store), expected, "{reader} after undo and redo");
    }
}
/// Edits of others bring no mark, so the next own edit does, though it changes no spill.
#[test]
fn a_mark_that_was_missing_already_comes_with_any_own_edit() {
    let mut store = empty(1);
    let in_the_way = Entry {
        row: 1,
        formula: "=7",
        ..HIGH
    };
    let theirs = [WIDE, in_the_way, HIGH].map(|entry| {
        let content = block(1, 1, &[Content::Formula(entry.formula)], None);
        cells((entry.row, entry.column), content)
    });
    store.make_confirmed(&theirs).unwrap();
    assert_eq!((shown(&store), mark_count(&store)), ([3.0, 2.0, 7.0], 0));

    for (typed, brings_mark) in [("1", true), ("2", false)] {
        let edit = format!(r#"[{{"action":"writeCells","target":"Data!D8","values":{typed}}}]"#);
        let added = apply(&mut store, &edit).1.unwrap().changes.added;
        assert_eq!((added.is_some(), mark_count(&store)), (brings_mark, 1));
    }
}

/// No spill was there before, so the one that starts first has the cells, as for everyone.
#[test]
fn two_spills_of_one_edit_want_one_cell() {
    let mut mine = empty(1);
    let edit = format!(
        r#"[{{"action":"writeCells","target":"Data!A3","values":[[{{"formula":"{}"}}]]}},
            {{"action":"writeCells","target":"Data!C1","values":[[{{"formula":"{}"}}]]}}]"#,
        WIDE.formula, HIGH.formula
    );
    let made = apply(&mut mine, &edit).1.unwrap().changes;

    assert!(made.added.is_none());
    assert_eq!((shown(&mine), mark_count(&mine)), ([3.0, 0.0, 2.0], 0));
}

/// Both mark A3, but one of them had put four rows above it.
#[test]
fn marks_that_two_people_make_at_the_same_time_stay_apart() {
    let (mut first, mut second) = (empty(1), empty(2));
    let rows = Lines::new(Axis::Row, 0, 4).unwrap();
    let mut accepted = vec![Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Insert(rows)),
    })];
    first.make_confirmed(&accepted).unwrap();

    let mut waiting = Vec::new();
    let mut undo_of_first = None;
    for edit in [WIDE, HIGH] {
        let (sent, undo) = own_edit(&mut first, edit);
        accepted.extend(sent);
        undo_of_first = Some(undo);
        waiting.extend(own_edit(&mut second, edit).0);
    }
    let formulas = ObjectFormulas { tabs: &first.tabs };
    let arrived = PassedEdit::new(&waiting, accepted, &formulas).unwrap();
    first.make_confirmed(&arrived.left).unwrap();

    let held = |store: &CellStore| [2, 6].map(|row| store.get_cell(0, row, 1).num());
    assert_eq!(held(&first), [2.0, 2.0]);
    first.make_undo(&undo_of_first.unwrap()).unwrap();
    assert_eq!((held(&first), mark_count(&first)), ([2.0, 2.0], 1));
}

/// A mark can move onto a cell that somebody else has marked.
#[test]
fn two_marks_on_a_blank_cell_go_and_a_new_one_still_comes() {
    let mut store = empty(1);
    own_edit(&mut store, WIDE);
    let twice: ObjectChanges = from_json(
        r#"[{"type":"spillHolder","sheetId":"s1","put":{"id":"a","cell":"D8"}},
            {"type":"spillHolder","sheetId":"s1","put":{"id":"b","cell":"D8"}}]"#,
    )
    .unwrap();
    store
        .make_confirmed(&[Change::Document(twice.into())])
        .unwrap();

    own_edit(&mut store, HIGH);

    assert_eq!(shown(&store), [3.0, 2.0, 0.0]);
    assert_eq!(mark_count(&store), 1);
}
