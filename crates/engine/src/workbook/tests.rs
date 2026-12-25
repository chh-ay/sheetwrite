use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    edits_from_json, Change, EditOptions, EditResult, EditStatus, OnRefusedCell, ProblemCode,
    SheetId,
};

use super::Workbook;
use crate::store::edits::made_changes::tests::{block, cells, Content};
use crate::store::CellStore;

/// Closes the rows in which column B says "Done".
const ROWS_THAT_ARE_DONE: &str = r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$B1=\"Done\""}"#;
const STATUS_OF_FIRST_ROW: &str = r#"{"id":"r2","areas":["B1"]}"#;

fn empty() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    Workbook::new(store)
}

fn write(workbook: &mut Workbook, target: &str, values: &str) -> EditResult {
    let edits =
        format!(r#"[{{"action":"writeCells","target":"Data!{target}","values":{values}}}]"#);
    let result = workbook.edit(edits_from_json(&edits).unwrap(), &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    result
}

/// Writes 5 as a part of the edit that gave `first`.
fn complete(workbook: &mut Workbook, first: &EditResult, cell: &str) -> EditResult {
    let edits = format!(r#"[{{"action":"writeCells","target":"Data!{cell}","values":[[5]]}}]"#);
    let options = EditOptions {
        completes: Some(first.local_revision),
        ..EditOptions::default()
    };
    workbook.edit(edits_from_json(&edits).unwrap(), &options)
}

/// Somebody else's edit, which no lock stops.
fn write_as_other(workbook: &mut Workbook, place: (usize, usize), content: Content) {
    let change = cells(place, block(1, 1, &[content], None));
    workbook.make_confirmed(vec![change]).unwrap();
}

fn protect(workbook: &mut Workbook, range: &str) {
    let change = format!(r#"[{{"type":"protectedRange","sheetId":"s1","put":{range}}}]"#);
    let answer = workbook.store.change_objects(&change);
    assert!(!answer.contains("\"code\""), "{answer}");
}

fn skipping() -> EditOptions {
    EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    }
}

/// The first two rows of columns A and B; a blank cell is an empty text.
fn shown(workbook: &Workbook) -> [String; 4] {
    [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(row, column)| {
        let cell = workbook.store().get_cell(0, row, column);
        match cell.string() {
            Some(text) => text,
            None if cell.num() == 0.0 => String::new(),
            None => cell.num().to_string(),
        }
    })
}

fn codes(result: &EditResult) -> Vec<ProblemCode> {
    let problems = result.problems.iter();
    problems.map(|problem| problem.code).collect()
}

#[test]
fn undo_and_redo_go_back_and_forth_until_a_new_edit() {
    let mut workbook = empty();
    let options = EditOptions::default();
    write(&mut workbook, "A1", "[[1]]");
    write(&mut workbook, "A1:A2", "[[2],[3]]");
    let both = shown(&workbook);

    assert_eq!(workbook.undo(&options).status, EditStatus::Changed);
    assert_eq!(shown(&workbook), ["1", "", "", ""]);
    assert_eq!(workbook.undo(&options).status, EditStatus::Changed);
    assert_eq!(shown(&workbook), ["", "", "", ""]);
    assert_eq!(workbook.undo(&options).status, EditStatus::Unchanged);

    workbook.redo(&options);
    workbook.redo(&options);
    assert_eq!(shown(&workbook), both);

    workbook.undo(&options);
    write(&mut workbook, "B1", "[[4]]");
    assert_eq!(workbook.redo(&options).status, EditStatus::Unchanged);
    assert_eq!(shown(&workbook), ["1", "4", "", ""]);
}

#[test]
fn an_undo_leaves_out_rows_that_somebody_else_has_closed() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "A1:A2", "[[1],[2]]");
    write_as_other(&mut workbook, (0, 1), Content::Text("Done"));

    let all_or_nothing = workbook.undo(&EditOptions::default());
    assert_eq!(all_or_nothing.status, EditStatus::Refused);
    assert_eq!(codes(&all_or_nothing), [ProblemCode::Locked]);
    assert_eq!(shown(&workbook), ["1", "Done", "2", ""]);

    let in_part = workbook.undo(&skipping());
    assert_eq!(in_part.status, EditStatus::Changed);
    assert_eq!(codes(&in_part), [ProblemCode::Locked]);
    assert_eq!(shown(&workbook), ["1", "Done", "", ""]);

    // Only what was taken back is made again.
    write_as_other(&mut workbook, (0, 1), Content::Text("Open"));
    write_as_other(&mut workbook, (0, 0), Content::Number(7.0));
    workbook.redo(&EditOptions::default());
    assert_eq!(shown(&workbook), ["7", "Open", "2", ""]);
}

#[test]
fn a_step_whose_cells_are_all_closed_makes_way_for_the_one_before_it() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "A2", "[[2]]");
    write(&mut workbook, "A1", "[[1]]");
    write_as_other(&mut workbook, (0, 1), Content::Text("Done"));

    let closed = workbook.undo(&EditOptions::default());
    assert_eq!(codes(&closed), [ProblemCode::Locked]);
    assert_eq!(shown(&workbook), ["1", "Done", "2", ""]);

    workbook.undo(&EditOptions::default());
    assert_eq!(shown(&workbook), ["1", "Done", "", ""]);
}

#[test]
fn an_undo_that_opens_a_row_writes_to_it() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "A1:B1", r#"[[1,"Open"]]"#);
    write(&mut workbook, "A1:B1", r#"[[5,"Done"]]"#);

    let result = workbook.undo(&EditOptions::default());

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(shown(&workbook), ["1", "Open", "", ""]);
}

/// Taken together, the undo would open the row. But the cell that opens it is closed for
/// another reason and stays as it is.
#[test]
fn an_undo_does_not_write_to_a_row_that_only_its_left_out_cell_would_open() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "A1:B1", r#"[[1,"Open"]]"#);
    write(&mut workbook, "A1:B1", r#"[[5,"Done"]]"#);
    protect(&mut workbook, STATUS_OF_FIRST_ROW);

    let result = workbook.undo(&skipping());

    assert_eq!(result.status, EditStatus::Unchanged, "{result:?}");
    assert_eq!(shown(&workbook), ["5", "Done", "", ""]);
}

#[test]
fn nobody_can_take_back_what_somebody_else_wrote() {
    let mut workbook = empty();
    write(&mut workbook, "A1:B1", "[[1,2]]");
    write_as_other(&mut workbook, (0, 0), Content::Number(9.0));

    let undone = workbook.undo(&EditOptions::default());
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["9", "", "", ""]);

    write_as_other(&mut workbook, (0, 1), Content::Number(8.0));
    let redone = workbook.redo(&EditOptions::default());
    assert_eq!(redone.status, EditStatus::Unchanged);
    assert_eq!(codes(&redone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["9", "8", "", ""]);
}

#[test]
fn undo_finds_my_cells_in_their_new_rows() {
    let mut workbook = empty();
    write(&mut workbook, "A1:B1", "[[1,2]]");
    write(&mut workbook, "A1:B1", "[[3,4]]");
    write_as_other(&mut workbook, (0, 1), Content::Number(9.0));
    let above = LineShift::Insert(Lines::new(Axis::Row, 0, 1).unwrap());
    let insert = Change::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(above),
    };
    workbook.make_confirmed(vec![insert]).unwrap();
    assert_eq!(shown(&workbook), ["", "", "3", "9"]);

    workbook.undo(&EditOptions::default());
    assert_eq!(shown(&workbook), ["", "", "1", "9"]);
    workbook.undo(&EditOptions::default());
    assert_eq!(shown(&workbook), ["", "", "", "9"]);

    workbook.redo(&EditOptions::default());
    workbook.redo(&EditOptions::default());
    assert_eq!(shown(&workbook), ["", "", "3", "9"]);
}

/// Column widths after a pivot: the page can only measure what it has drawn.
#[test]
fn an_edit_that_completes_the_last_one_is_undone_with_it() {
    let mut workbook = empty();
    let options = EditOptions::default();
    let first = write(&mut workbook, "A1", "[[1]]");
    complete(&mut workbook, &first, "B1");
    assert_eq!(shown(&workbook), ["1", "5", "", ""]);

    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["", "", "", ""]);
    // The first one is undone, so there is nothing to complete.
    let too_late = complete(&mut workbook, &first, "B2");
    assert_eq!(too_late.status, EditStatus::Unchanged);
    workbook.redo(&options);
    assert_eq!(shown(&workbook), ["1", "5", "", ""]);

    write(&mut workbook, "A2", "[[3]]");
    complete(&mut workbook, &first, "B2");
    assert_eq!(shown(&workbook), ["1", "5", "3", "5"]);
    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["1", "5", "", "5"]);
}
