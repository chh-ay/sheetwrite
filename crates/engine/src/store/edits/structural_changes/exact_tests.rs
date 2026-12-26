use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::BlockCells;
use sheetwrite_document::edit::CellChange;
use sheetwrite_document::edit::Change;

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
