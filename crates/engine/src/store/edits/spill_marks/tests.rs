use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{from_json, Change, ObjectChanges, SheetId};

use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::made_changes::tests::{block, cells, Content};
use crate::store::edits::made_changes::MadeChanges;
use crate::store::CellStore;

fn empty() -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    store
}

/// Both want C3.
fn wide_and_high() -> [Change; 2] {
    [((2, 0), "=SEQUENCE(1,3)"), ((0, 2), "=SEQUENCE(3)")]
        .map(|(place, text)| cells(place, block(1, 1, &[Content::Formula(text)], None)))
}

fn own_edit(store: &mut CellStore, change: &Change) -> MadeChanges {
    let mut steps = store.changes_in_steps(WholeEdit::New);
    steps.make_confirmed(std::slice::from_ref(change)).unwrap();
    steps.finish().unwrap()
}

/// What is in the cell that both want, and in the last cell of each.
fn shown(store: &CellStore) -> [f64; 3] {
    [(2, 2), (2, 1), (1, 2)].map(|(row, column)| store.get_cell(0, row, column).num())
}

#[test]
fn the_spill_that_held_the_cells_keeps_them_for_everyone() {
    let [wide, high] = wide_and_high();
    for (edits, expected) in [
        ([&high, &wide], [3.0, 0.0, 2.0]),
        ([&wide, &high], [3.0, 2.0, 0.0]),
    ] {
        let (mut mine, mut theirs) = (empty(), empty());
        let mut last_undo = None;
        for change in edits {
            let made = own_edit(&mut mine, change);
            let sent: Vec<_> = std::iter::once(change.clone()).chain(made.added).collect();
            theirs.make_confirmed(&sent).unwrap();
            last_undo = Some(made.undo);
        }
        assert_eq!([shown(&mine), shown(&theirs)], [expected; 2]);

        let redo = mine.make_undo(&last_undo.unwrap()).unwrap().undo;
        assert_eq!(mine.sheet_objects(0, "spillHolder").as_deref(), Some("[]"));
        mine.make_undo(&redo).unwrap();
        assert_eq!(shown(&mine), expected);
    }
}

/// A mark can move onto a cell that somebody else has marked.
#[test]
fn two_marks_on_a_blank_cell_go_and_a_new_one_still_comes() {
    let [wide, high] = wide_and_high();
    let mut store = empty();
    own_edit(&mut store, &wide);
    let twice: ObjectChanges = from_json(
        r#"[{"type":"spillHolder","sheetId":"s1","put":{"id":"a","cell":"D8"}},
            {"type":"spillHolder","sheetId":"s1","put":{"id":"b","cell":"D8"}}]"#,
    )
    .unwrap();
    store
        .make_confirmed(&[Change::Document(twice.into())])
        .unwrap();

    let made = own_edit(&mut store, &high);

    assert!(made.added.is_some());
    assert_eq!(shown(&store), [3.0, 2.0, 0.0]);
    let marks = store.sheet_objects(0, "spillHolder").unwrap();
    assert_eq!(marks.matches(r#""cell":"A3""#).count(), 1);
    assert_eq!(marks.matches("cell").count(), 1);
}

#[test]
fn a_new_mark_leaves_one_alone_that_moved_away_from_its_cell() {
    let mut store = empty();
    let dispute = wide_and_high();
    for change in &dispute {
        own_edit(&mut store, change);
    }
    let rows = Lines::new(Axis::Row, 0, 4).unwrap();
    let inserted = Change::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Insert(rows)),
    };
    own_edit(&mut store, &inserted);
    for change in &dispute {
        own_edit(&mut store, change);
    }

    let held = [(2, 1), (6, 1)].map(|(row, column)| store.get_cell(0, row, column).num());
    assert_eq!(held, [2.0, 2.0]);
    assert_eq!(
        store
            .sheet_objects(0, "spillHolder")
            .unwrap()
            .matches("cell")
            .count(),
        2
    );
}
