use sheetwrite_base::{Area, Axis, Cut, LineMove, LineShift, Lines, Shift};
use sheetwrite_document::{BlockCells, CellChange, Change, MadeBy, MoveChange, SheetId};

use super::tests::{shift_on, with_a_pivot};
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::made_changes::tests::{at, block, cells, Content, LAST_COLUMN, LAST_ROW};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;
use crate::tests::support::set_header_table;

const OBJECTS: &str = r#"[
    {"type":"table","sheetId":"s3","put":{"id":"t2","name":"Costs","area":"F3:G6","columns":[
        {"id":"c1","name":"Kind"},{"id":"c2","name":"Sum"}]}},
    {"type":"note","sheetId":"s3","put":{"id":"n1","cell":"F5","text":"first"}},
    {"type":"merge","sheetId":"s3","put":{"id":"m1","area":"D11:E12"}}
]"#;

fn full_workbook() -> CellStore {
    let mut store = with_a_pivot();
    let sheet = store.add_sheet(8, 14);
    store.set_sheet_name(sheet, "s3", "Rest");
    let columns = [("c1", "Region"), ("c2", "Quarter")];
    assert!(set_header_table(
        &mut store,
        ("t1", "Sales"),
        0,
        [0, 0, 5, 1],
        &columns
    ));
    assert!(store.set_named_range("Rate", -1, 0, 3, 2, 3, 2));

    store.begin_mutation();
    store.set_number(sheet, 0, 0, 5.0, 0);
    store.set_number(sheet, 5, 1, 9.0, 0);
    for (row, column, formula) in [
        (0, 1, "=SEQUENCE(2,2)*A1"),
        (4, 1, "=SEQUENCE(3,1)"),
        (8, 3, "=E9+1"),
        (8, 4, "=D9+1"),
        (9, 0, "=RAND()"),
        (10, 0, "=SUM(Sales[Quarter])"),
        (11, 0, "=Rate*2"),
        (12, 0, "=H1*2"),
        (13, 0, "=NOW()"),
        (10, 3, "=SEQUENCE(1,2)"),
    ] {
        store.set_formula(sheet, row, column, formula, 0);
    }
    store.commit_sources();

    let changed = store.change_objects(OBJECTS);
    assert!(changed.starts_with(r#"{"changed""#), "{changed}");
    // Not calculated yet: `=H1*2`, and the spill that the merge stops.
    store.set_number(sheet, 0, 7, 21.0, 0);
    store
}

fn on_rest(row: usize, column: usize, content: Content) -> Change {
    let one = block(1, 1, &[content], None);
    let write = CellChange::Block {
        sheet: SheetId::new("s3").unwrap(),
        cells: BlockCells::at(at(row, column), one).unwrap(),
    };
    write.into()
}

/// Numbers in A1:A14 of the third sheet, and formulas that read them.
fn with_readers() -> CellStore {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other"), ("s3", "Rest")] {
        let sheet = store.add_sheet(8, 20);
        store.set_sheet_name(sheet, id, name);
    }

    store.begin_mutation();
    for row in 0..14_u32 {
        store.set_number(2, row as usize, 0, f64::from(row) + 1.0, 0);
    }
    for (sheet, row, column, formula) in [
        (2, 8, 5, "=A3+1"),
        (2, 9, 5, "=A5*10"),
        (2, 10, 5, "=SUM(A3:A4)"),
        (2, 11, 5, "=1+1"),
        (2, 12, 5, "=F12+A3"),
        (2, 13, 5, "=COUNT(A:A)"),
        (2, 14, 5, "=SUM(3:3)"),
        (2, 15, 5, "=SUM(F17#)"),
        (2, 16, 5, "=SEQUENCE(1,2)"),
        (2, 17, 5, "=IFERROR(A3,LET(q,A4,q))"),
        (2, 2, 3, "=A3"),
        (0, 4, 1, "=Rest!A3"),
        (0, 5, 1, "=7+0"),
    ] {
        store.set_formula(sheet, row, column, formula, 0);
    }
    store.commit_sources();
    store
}

/// What an undo writes behind its move changes formulas that have only moved until then.
#[test]
fn an_undo_or_a_redo_that_is_taken_back_leaves_the_whole_workbook_as_it_was() {
    let lines = |axis, first, count| Lines::new(axis, first, count).unwrap();
    let cut = |from: [usize; 4], to: (usize, usize)| {
        let source = Area::new(at(from[0], from[1]), at(from[2], from[3]));
        Change::Move(MoveChange::Shift {
            sheet: SheetId::new("s3").unwrap(),
            shift: Shift::Cut(Cut::new(source, at(to.0, to.1)).unwrap()),
        })
    };
    let moved = |from, count, to| {
        let all = lines(Axis::Row, from, count);
        shift_on("s3", LineShift::Move(LineMove::new(all, to).unwrap()))
    };
    let shift = |own| shift_on("s3", own);
    let edits = [
        (
            "row 3 goes",
            shift(LineShift::Remove(lines(Axis::Row, 2, 1))),
        ),
        (
            "rows 2 to 4 go",
            shift(LineShift::Remove(lines(Axis::Row, 1, 3))),
        ),
        (
            "column A goes",
            shift(LineShift::Remove(lines(Axis::Column, 0, 1))),
        ),
        (
            "two rows come",
            shift(LineShift::Insert(lines(Axis::Row, 2, 2))),
        ),
        ("rows move", moved(2, 2, 9)),
        ("the last row moves up", moved(3, 1, 1)),
        ("a cell onto A3", cut([0, 0, 0, 0], (2, 0))),
        ("cells with formulas", cut([8, 5, 10, 5], (4, 6))),
        ("A3 goes away", cut([2, 0, 2, 0], (12, 7))),
    ];

    for (name, edit) in edits {
        let mut store = with_readers();
        let mut steps = store.make_own(&[edit]).unwrap().undo;
        for direction in ["undo", "redo", "second undo"] {
            let whole = whole_store(&store);
            let parts = steps.parts().iter().map(|own| own.part.clone());
            let mut tried = store.changes_in_steps(WholeEdit::MadeBefore);
            tried
                .make_all(parts.map(|part| (part, MadeBy::Undo)).collect())
                .unwrap();
            tried.take_back();
            assert!(whole_store(&store) == whole, "{name}, {direction}");

            steps = store.make_undo(&steps).unwrap().undo;
        }
    }
}

#[test]
fn an_edit_that_is_taken_back_leaves_the_whole_workbook_as_it_was() {
    let row = |row| Lines::new(Axis::Row, row, 1).unwrap();
    let source_number = |row| cells((row, 2), block(1, 1, &[Content::Number(1_000.0)], None));
    let too_far = on_rest(LAST_ROW, LAST_COLUMN, Content::Number(1.0));
    let into_the_table = LineMove::new(row(9), 4).unwrap();
    let mut tried = full_workbook();
    let before = whole_store(&tried);

    let mut steps = tried.changes_in_steps(WholeEdit::MadeBefore);
    for step in [
        // The spill gets the cell of the typed 9, and then loses one to the 7.
        on_rest(5, 1, Content::Blank),
        on_rest(6, 1, Content::Number(7.0)),
        on_rest(0, 0, Content::Number(6.0)),
        source_number(2),
        on_rest(11, 0, Content::Number(8.0)),
        // The sheet grows for it, and stays larger.
        on_rest(99, 0, Content::Number(1.0)),
        shift_on("s3", LineShift::Move(into_the_table)),
        shift_on("s3", LineShift::Insert(row(1))),
        // The table loses its last rows, and the name its cell.
        shift_on(
            "s1",
            LineShift::Remove(Lines::new(Axis::Row, 3, 3).unwrap()),
        ),
        // The pivot loses the last row of its source.
        shift_on("s1", LineShift::Remove(row(9))),
    ] {
        steps.make_confirmed(&[step]).unwrap();
        _ = steps.calculated_store();
    }
    let row_count = steps.store().sheets[2].cells.row_count();
    let refused = [shift_on("s3", LineShift::Insert(row(1))), too_far];
    assert!(steps.make_confirmed(&refused).is_err());
    assert_eq!(steps.store().sheets[2].cells.row_count(), row_count);
    steps.take_back();
    assert_eq!(whole_store(&tried), before);

    let mut untouched = full_workbook();
    for store in [&mut tried, &mut untouched] {
        let next = [source_number(5), on_rest(0, 0, Content::Number(3.0))];
        store.make_confirmed(&next).unwrap();
    }
    assert_eq!(whole_store(&tried), whole_store(&untouched));
}
