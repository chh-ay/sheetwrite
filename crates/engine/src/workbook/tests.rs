mod beside_others;
mod copies;
mod emptied_tables;
mod input_text;
mod last_filled_cell;
mod locked_by_status;
mod moved_places;
mod opened_formulas;
mod opened_locks;
mod undo;
mod undone_objects;
mod version;
mod whole_edits;

use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    edits_from_json, CellChange, Change, DocumentChanges, EditOptions, EditResult, EditStatus,
    MoveChange, ObjectChange, ObjectChanges, ObjectId, ObjectKey, ObjectScope, ObjectType,
    OnRefusedCell, Opening, OthersChange, ProblemCode, ScatteredCells, SettingsChange, SheetId,
    UndoOptions,
};

use super::steps::Finished;
use super::Workbook;
use crate::store::edits::made_changes::tests::{at, block, cells, Content};
use crate::store::pivot_tests::{fixture, make_fixture_pivot};
use crate::store::CellStore;
use crate::tests::support::formula_text;

/// Closes the rows in which column B says "Done".
const ROWS_THAT_ARE_DONE: &str = r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$B1=\"Done\""}"#;
const INSERT_ROW_1: &str = r#"{"action":"insertCells","target":"Data!1:1"}"#;
const SORT_DOWN: &str = r#"{"action":"sortRows","target":"Data!A1:B2","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;
const STATUS_OF_FIRST_ROW: &str = r#"{"id":"r2","areas":["B1"]}"#;

fn workbook_of(store: CellStore) -> Workbook {
    Workbook::new(store, Opening::new(1))
}

fn empty() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    workbook_of(store)
}

fn write(workbook: &mut Workbook, target: &str, values: &str) -> EditResult {
    let edit = format!(r#"{{"action":"writeCells","target":"{target}","values":{values}}}"#);
    make(workbook, &edit)
}

fn make(workbook: &mut Workbook, edit: &str) -> EditResult {
    let edits = edits_from_json(&format!("[{edit}]")).unwrap();
    let result = workbook.edit(edits, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    result
}

/// Writes 5 as a part of the edit that gave `first`.
fn complete(workbook: &mut Workbook, first: &EditResult, cell: &str) -> EditResult {
    let edits = format!(r#"[{{"action":"writeCells","target":"Data!{cell}","values":[[5]]}}]"#);
    let options = EditOptions {
        completes: Some(first.version),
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
    let answer = workbook.store_for_old_calls().change_objects(&change);
    assert!(!answer.contains("\"code\""), "{answer}");
}

/// In A1:B3.
fn with_table() -> Workbook {
    let mut workbook = empty();
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A1:B3",
        "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}}]"#;
    let answer = workbook.store_for_old_calls().change_objects(table);
    assert!(!answer.contains("\"code\""), "{answer}");
    workbook
}

fn skipping() -> UndoOptions {
    UndoOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..UndoOptions::default()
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

/// My formula waits for the server while somebody else turns its table into cells. Their
/// edit counts first, so mine is taken off, and goes on again after it.
#[test]
fn a_formula_whose_table_became_cells_meanwhile_is_the_same_for_everybody() {
    let removal = ObjectChange::Remove(ObjectKey {
        scope: ObjectScope::Sheet(SheetId::new("s1").unwrap()),
        object_type: ObjectType::Table,
        id: ObjectId::new("t1").unwrap(),
    });
    let to_cells = Change::Document(ObjectChanges::new(vec![removal]).unwrap().into());
    let formula = r#"[[{"formula":"=SUM(Sales[Count])"}]]"#;
    let in_c1 = |workbook: &Workbook| {
        let store = workbook.store();
        let shown = store.get_cell(0, 0, 2).string();
        (formula_text(store, 0, 0, 2), shown)
    };

    let mut mine = with_table();
    write(&mut mine, "Data!C1", formula);
    let taken_off = mine.undo(&UndoOptions::default());
    assert_eq!(taken_off.status, EditStatus::Changed);
    mine.make_confirmed(vec![to_cells.clone()]).unwrap();
    write(&mut mine, "Data!C1", formula);

    let mut theirs = with_table();
    theirs.make_confirmed(vec![to_cells]).unwrap();
    write(&mut theirs, "Data!C1", formula);

    assert_eq!(in_c1(&mine), in_c1(&theirs));
    assert_eq!(in_c1(&mine).1.as_deref(), Some("#NAME?"));
}

#[test]
fn undo_and_redo_go_back_and_forth_until_a_new_edit() {
    let mut workbook = empty();
    let options = UndoOptions::default();
    write(&mut workbook, "Data!A1", "[[1]]");
    write(&mut workbook, "Data!A1:A2", "[[2],[3]]");
    let both = shown(&workbook);

    assert_eq!(workbook.undo(&options).status, EditStatus::Changed);
    assert_eq!(shown(&workbook), ["1", "", "", ""]);
    assert_eq!(workbook.undo(&options).status, EditStatus::Changed);
    assert_eq!(shown(&workbook), ["", "", "", ""]);
    assert_eq!(workbook.undo(&options).status, EditStatus::Unchanged);
    assert_eq!((workbook.can_undo(), workbook.can_redo()), (false, true));

    workbook.redo(&options);
    workbook.redo(&options);
    assert_eq!(shown(&workbook), both);
    assert_eq!((workbook.can_undo(), workbook.can_redo()), (true, false));

    workbook.undo(&options);
    write(&mut workbook, "Data!B1", "[[4]]");
    assert!(!workbook.can_redo());
    assert_eq!(workbook.redo(&options).status, EditStatus::Unchanged);
    assert_eq!(shown(&workbook), ["1", "4", "", ""]);
}

#[test]
fn an_undo_leaves_out_rows_that_somebody_else_has_closed() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    write_as_other(&mut workbook, (0, 1), Content::Text("Done"));

    let all_or_nothing = workbook.undo(&UndoOptions::default());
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
    workbook.redo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["7", "Open", "2", ""]);
}

#[test]
fn a_step_whose_cells_are_all_closed_makes_way_for_the_one_before_it() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A2", "[[2]]");
    write(&mut workbook, "Data!A1", "[[1]]");
    write_as_other(&mut workbook, (0, 1), Content::Text("Done"));

    let closed = workbook.undo(&UndoOptions::default());
    assert_eq!(codes(&closed), [ProblemCode::Locked]);
    assert_eq!(shown(&workbook), ["1", "Done", "2", ""]);

    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["1", "Done", "", ""]);
}

#[test]
fn an_undo_that_opens_a_row_writes_to_it() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:B1", r#"[[1,"Open"]]"#);
    write(&mut workbook, "Data!A1:B1", r#"[[5,"Done"]]"#);

    let result = workbook.undo(&UndoOptions::default());

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(shown(&workbook), ["1", "Open", "", ""]);
}

/// The person's own "Done" closed the row, so it doesn't stop the undo. Only the cell that
/// somebody has closed since stays.
#[test]
fn an_undo_writes_to_a_row_that_its_own_edit_closed() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:B1", r#"[[1,"Open"]]"#);
    write(&mut workbook, "Data!A1:B1", r#"[[5,"Done"]]"#);
    protect(&mut workbook, STATUS_OF_FIRST_ROW);

    let result = workbook.undo(&skipping());

    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(shown(&workbook), ["1", "Done", "", ""]);
}

#[test]
fn nobody_can_take_back_what_somebody_else_wrote() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B1", "[[1,2]]");
    write_as_other(&mut workbook, (0, 0), Content::Number(9.0));

    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["9", "", "", ""]);

    write_as_other(&mut workbook, (0, 1), Content::Number(8.0));
    let redone = workbook.redo(&UndoOptions::default());
    assert_eq!(redone.status, EditStatus::Unchanged);
    assert_eq!(codes(&redone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["9", "8", "", ""]);
}

/// `text` in A1.
fn formula_in_a1(text: &'static str) -> (SheetId, ScatteredCells) {
    let formula = block(1, 1, &[Content::Formula(text)], None);
    let cells = ScatteredCells::new(vec![at(0, 0)], formula).unwrap();
    (SheetId::new("s1").unwrap(), cells)
}

#[test]
fn a_formula_that_somebody_else_wrote_over_mine_stays() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", r#"{"formula":"=1+1"}"#);
    write(&mut workbook, "Data!A1", r#"{"formula":"=2+2"}"#);
    let (sheet, cells) = formula_in_a1("=3+3");
    let theirs = Change::Cells(CellChange::ScatteredCells { sheet, cells });
    workbook.make_confirmed(vec![theirs]).unwrap();

    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["6", "", "", ""]);
}

/// Somebody else removes row 5 and takes that back.
fn remove_row_5_and_undo(workbook: &mut Workbook, a1: &'static str) {
    let row_5 = Lines::new(Axis::Row, 4, 1).unwrap();
    let [remove, insert] = [LineShift::Remove(row_5), LineShift::Insert(row_5)].map(|edit| {
        let sheet = SheetId::new("s1").unwrap();
        let shift = Shift::Lines(edit);
        Change::Move(MoveChange::Shift { sheet, shift })
    });
    let b5 = cells((4, 1), block(1, 1, &[Content::Number(7.0)], None));
    let (sheet, cells) = formula_in_a1(a1);
    let followed = Change::Cells(CellChange::FollowedFormulas { sheet, cells });
    workbook.make_confirmed(vec![remove]).unwrap();
    workbook.make_confirmed(vec![insert, b5, followed]).unwrap();
}

#[test]
fn a_formula_that_only_followed_their_rows_is_still_mine() {
    let mut workbook = empty();
    write(&mut workbook, "Data!B5", "7");
    write(&mut workbook, "Data!A1", "3");
    write(&mut workbook, "Data!A1", r#"{"formula":"=B5"}"#);
    remove_row_5_and_undo(&mut workbook, "=B5");
    assert_eq!(shown(&workbook), ["7", "", "", ""]);

    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(codes(&undone), []);
    assert_eq!(shown(&workbook), ["3", "", "", ""]);
}

#[test]
fn undo_finds_my_cells_in_their_new_rows() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B1", "[[1,2]]");
    write(&mut workbook, "Data!A1:B1", "[[3,4]]");
    write_as_other(&mut workbook, (0, 1), Content::Number(9.0));
    let above = LineShift::Insert(Lines::new(Axis::Row, 0, 1).unwrap());
    let insert = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(above),
    });
    workbook.make_confirmed(vec![insert]).unwrap();
    assert_eq!(shown(&workbook), ["", "", "3", "9"]);

    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["", "", "1", "9"]);
    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["", "", "", "9"]);

    workbook.redo(&UndoOptions::default());
    workbook.redo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["", "", "3", "9"]);
}

/// Column widths after a pivot: the page can only measure what it has drawn.
#[test]
fn an_edit_that_completes_the_last_one_is_undone_with_it() {
    let mut workbook = empty();
    let options = UndoOptions::default();
    let first = write(&mut workbook, "Data!A1", "[[1]]");
    complete(&mut workbook, &first, "B1");
    assert_eq!(shown(&workbook), ["1", "5", "", ""]);

    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["", "", "", ""]);
    // The first one is undone, so there is nothing to complete.
    let too_late = complete(&mut workbook, &first, "B2");
    assert_eq!(too_late.status, EditStatus::Unchanged);
    workbook.redo(&options);
    assert_eq!(shown(&workbook), ["1", "5", "", ""]);

    write(&mut workbook, "Data!A2", "[[3]]");
    complete(&mut workbook, &first, "B2");
    assert_eq!(shown(&workbook), ["1", "5", "3", "5"]);
    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["1", "5", "", "5"]);
}

/// I was told that the 2 stays, so no later undo may take it.
#[test]
fn what_an_undo_could_not_take_back_stays_for_the_steps_before_it() {
    let mut workbook = empty();
    let options = UndoOptions::default();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:A2", "[[1],[1]]");
    write(&mut workbook, "Data!A1", "[[2]]");
    write_as_other(&mut workbook, (0, 1), Content::Text("Done"));
    assert_eq!(codes(&workbook.undo(&options)), [ProblemCode::Locked]);
    write_as_other(&mut workbook, (0, 1), Content::Text("Open"));

    workbook.undo(&options);

    assert_eq!(shown(&workbook), ["2", "Open", "", ""]);
}

/// As above, but the undo takes back the rest of the step.
#[test]
fn a_cell_that_an_undo_left_out_stays_for_the_steps_before_it() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:A2", "[[1],[1]]");
    write(&mut workbook, "Data!A1:A2", "[[2],[2]]");
    write_as_other(&mut workbook, (0, 1), Content::Text("Done"));
    workbook.undo(&skipping());
    assert_eq!(shown(&workbook), ["2", "Done", "1", ""]);
    write_as_other(&mut workbook, (0, 1), Content::Text("Open"));

    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["2", "Open", "", ""]);
}

/// Deleting the row changed the formula without asking its lock, so the undo may, too.
#[test]
fn a_row_comes_back_with_the_locked_formula_that_names_it() {
    let mut workbook = empty();
    write(
        &mut workbook,
        "Data!A1:A2",
        r#"[[{"formula":"=A2+1"}],[4]]"#,
    );
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!2:2"}"#,
    );
    protect(&mut workbook, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(shown(&workbook), ["5", "", "4", ""]);
}

/// The first undo can't sort back, so it says why. The second one must not clear the place
/// where the sort has put somebody else's 5.
#[test]
fn a_sort_that_lost_a_row_stays_and_so_does_what_it_moved() {
    let mut workbook = empty();
    write_as_other(&mut workbook, (0, 0), Content::Number(5.0));
    write(&mut workbook, "Data!A2", "[[9]]");
    make(&mut workbook, SORT_DOWN);
    assert_eq!(shown(&workbook), ["9", "", "5", ""]);
    let first_row = LineShift::Remove(Lines::new(Axis::Row, 0, 1).unwrap());
    let remove = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(first_row),
    });
    workbook.make_confirmed(vec![remove]).unwrap();

    let sorted = workbook.undo(&UndoOptions::default());
    assert_eq!(sorted.status, EditStatus::Refused);
    assert_eq!(codes(&sorted), [ProblemCode::ChangedByOther]);
    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["5", "", "", ""]);
}

/// No step knows what to do about other tabs yet, so none is left on wrong cells.
#[test]
fn steps_that_cannot_be_fitted_go() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "[[1]]");

    let theirs = Finished::WithoutStep(vec![OthersChange::TabsOrSettings]);
    let formulas = workbook.store.shown().object_formulas();
    assert!(workbook.steps.take_in(theirs, &formulas).is_some());

    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(undone.status, EditStatus::Unchanged);
    assert_eq!(shown(&workbook), ["1", "", "", ""]);
}

/// A redo first takes away what the undo brought back, here the table's column.
#[test]
fn a_column_of_a_table_goes_again_after_an_undo() {
    let mut workbook = with_table();
    write(&mut workbook, "Data!A1:B2", r#"[["Item","Count"],[1,2]]"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!A:A"}"#,
    );
    let after = shown(&workbook);
    workbook.undo(&UndoOptions::default());

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
    assert_eq!(shown(&workbook), after);
}

/// In row 1 the formula fills one cell. The sort takes it to row 2, where it fills two.
#[test]
fn rows_are_sorted_back_although_an_array_fills_them_now() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    let edits = format!(
        r#"[{{"action":"writeCells","target":"Data!B1","values":[[{{"formula":"=SEQUENCE(1,ROW())"}}]]}},{}]"#,
        SORT_DOWN.replace("A1:B2", "A1:C2")
    );
    let made = workbook.edit(edits_from_json(&edits).unwrap(), &EditOptions::default());
    assert_eq!(made.status, EditStatus::Changed, "{made:?}");

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(shown(&workbook), ["1", "", "2", ""]);
}

#[test]
fn cells_that_were_cleared_beside_a_sort_ask_their_locks() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B2", "[[1,3],[2,4]]");
    let edits = format!(
        r#"[{{"action":"clearCells","target":"Data!B1"}},{}]"#,
        SORT_DOWN.replace("A1:B2", "A1:A2")
    );
    let made = workbook.edit(edits_from_json(&edits).unwrap(), &EditOptions::default());
    assert_eq!(made.status, EditStatus::Changed, "{made:?}");
    protect(&mut workbook, r#"{"id":"r1","areas":["B1"]}"#);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::Protected]);
    assert_eq!(shown(&workbook), ["2", "", "1", "4"]);
}

/// The range is always locked, but it lets rows be inserted, and nothing is in this one.
#[test]
fn a_row_inserted_into_a_locked_range_can_go_again() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    protect(&mut workbook, r#"{"id":"r1","areas":["A1:B3"]}"#);
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!2:2"}"#,
    );
    assert_eq!(shown(&workbook), ["1", "", "", ""]);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(shown(&workbook), ["1", "", "2", ""]);
}

#[test]
fn pushed_cells_come_back_in_the_rows_that_somebody_else_moved() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B1", "[[1,2]]");
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!A1","shift":"left"}"#,
    );
    assert_eq!(shown(&workbook), ["2", "", "", ""]);
    let above = LineShift::Insert(Lines::new(Axis::Row, 0, 1).unwrap());
    let insert = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(above),
    });
    workbook.make_confirmed(vec![insert]).unwrap();

    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "1", "2"]);
}

fn filled_4_by_4() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 6);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    let numbers: Vec<_> = (1_u8..=16)
        .map(|number| Content::Number(f64::from(number)))
        .collect();
    let filled = cells((0, 0), block(4, 4, &numbers, None));
    workbook.make_confirmed(vec![filled]).unwrap();
    workbook
}

fn all_numbers(workbook: &Workbook) -> Vec<f64> {
    let places = (0..8).flat_map(|row| (0..8).map(move |column| (row, column)));
    let shown = places.map(|(row, column)| workbook.store().get_cell(0, row, column).num());
    shown.collect()
}

/// I push cells aside, somebody else inserts or removes one line, and I undo. Unless that is
/// refused with its reason, the sheet has to be as if I had never pushed anything.
fn check_pushed_cells(action: &str, shift: &str, theirs: LineShift) {
    let their_edit = || {
        vec![Change::Move(MoveChange::Shift {
            sheet: SheetId::new("s1").unwrap(),
            shift: Shift::Lines(theirs),
        })]
    };
    let mut expected = filled_4_by_4();
    expected.make_confirmed(their_edit()).unwrap();
    let mut workbook = filled_4_by_4();
    make(
        &mut workbook,
        &format!(r#"{{"action":"{action}","target":"Data!B2:B3","shift":"{shift}"}}"#),
    );
    workbook.make_confirmed(their_edit()).unwrap();
    let before = all_numbers(&workbook);

    let undone = workbook.undo(&UndoOptions::default());

    let case = format!("{action} {shift}, then {theirs:?}: {undone:?}");
    if undone.status != EditStatus::Refused {
        assert_eq!(all_numbers(&workbook), all_numbers(&expected), "{case}");
        return;
    }
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther], "{case}");
    assert_eq!(all_numbers(&workbook), before, "{case}");
    // Only a line among the pushed cells is a reason.
    let pushed = if matches!(shift, "up" | "down") {
        Axis::Row
    } else {
        Axis::Column
    };
    let first = match theirs {
        LineShift::Insert(lines) | LineShift::Remove(lines) => lines.first(),
        LineShift::Move(moved) => moved.from().first(),
    };
    let is_among_them = first >= 1 && (theirs.axis() == pushed || first <= 2);
    assert!(is_among_them, "{case}");
}

#[test]
fn pushed_cells_come_back_beside_any_line_of_somebody_else() {
    let each_line = || {
        let axes = [Axis::Row, Axis::Column].into_iter();
        let lines = axes.flat_map(|axis| (0..6).map(move |at| Lines::new(axis, at, 1).unwrap()));
        lines.flat_map(|line| [LineShift::Insert(line), LineShift::Remove(line)])
    };

    for (action, shift) in [
        ("deleteCells", "up"),
        ("deleteCells", "left"),
        ("insertCells", "down"),
        ("insertCells", "right"),
    ] {
        each_line().for_each(|theirs| check_pushed_cells(action, shift, theirs));
    }
}

/// My sort brought "Done" into row 1, so it is locked now, and the sort doesn't take all of
/// its cells along. It wasn't locked before.
#[test]
fn a_sort_that_locked_a_row_can_be_undone() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:A2", r#"[["Blue"],["Done"]]"#);
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["B1:C1"],"lockedWhen":"=$A1=\"Done\""}"#,
    );
    make(&mut workbook, SORT_DOWN);
    assert_eq!(shown(&workbook), ["Done", "", "Blue", ""]);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(shown(&workbook), ["Blue", "", "Done", ""]);
}

/// The sheet lets rows be inserted and not deleted. The undo takes back what was allowed.
#[test]
fn an_inserted_row_can_go_again_where_no_row_may_be_deleted() {
    let mut workbook = empty();
    let protection = sheetwrite_document::from_json(r#"{"allowsInsertingRows":true}"#).unwrap();
    let of_sheet = DocumentChanges {
        settings: vec![(
            SheetId::new("s1").unwrap(),
            SettingsChange::Protection(Some(protection)),
        )],
        ..DocumentChanges::default()
    };
    workbook
        .make_confirmed(vec![Change::Document(of_sheet)])
        .unwrap();
    make(&mut workbook, INSERT_ROW_1);

    for _ in 0..2 {
        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
        let redone = workbook.redo(&UndoOptions::default());
        assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
    }
}

/// No row moves, but the table remembers the keys.
#[test]
fn sorting_a_sorted_table_can_be_undone() {
    let mut workbook = with_table();
    write(&mut workbook, "Data!A2:B3", "[[2,0],[1,0]]");
    make(&mut workbook, &SORT_DOWN.replace("A1:B2", "A2:B3"));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
}

/// The locked rows can be sorted back, as each keeps its lock. The cell that I wrote before
/// the sort is in one of them.
#[test]
fn cells_that_were_written_before_a_sort_ask_their_locks() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    write(&mut workbook, "Data!B2", r#"[["x"]]"#);
    let edits =
        format!(r#"[{{"action":"writeCells","target":"Data!A2","values":[[9]]}},{SORT_DOWN}]"#);
    let made = workbook.edit(edits_from_json(&edits).unwrap(), &EditOptions::default());
    assert_eq!(made.status, EditStatus::Changed, "{made:?}");
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$B1=\"x\""}"#,
    );

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::Locked]);
    assert_eq!(shown(&workbook), ["9", "x", "1", ""]);
}

#[test]
fn the_oldest_steps_go_when_there_are_more_than_200() {
    let mut workbook = empty();
    for number in 1..=203 {
        write(&mut workbook, "Data!A1", &format!("[[{number}]]"));
    }

    for _ in 0..200 {
        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed);
    }

    assert_eq!(shown(&workbook), ["3", "", "", ""]);
    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(undone.status, EditStatus::Unchanged);
}

fn insert_row_with(workbook: &mut Workbook, options: &EditOptions) {
    let edits = edits_from_json(&format!("[{INSERT_ROW_1}]")).unwrap();
    let result = workbook.edit(edits, options);
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
}

/// Its cells are closed in any case. The permission from before the edit counts.
#[test]
fn a_protected_range_is_changed_by_everyone_unless_it_has_a_permission() {
    const REMOVED: &str =
        r#"{"action":"removeObject","sheetName":"Data","type":"protectedRange","id":"r"}"#;
    const RENAMED: &str = r#"{"action":"setObject","sheetName":"Data","type":"protectedRange","id":"r","object":{"label":"Totals"}}"#;
    const OPENED: &str = r#"{"action":"setObject","sheetName":"Data","type":"protectedRange","id":"r","object":{"permission":null}}"#;
    let open = r#"{"id":"r","areas":["A1"]}"#;
    let open_with_lock = r#"{"id":"r","areas":["A1"],"lockedWhen":"=TRUE"}"#;
    let of_finance = r#"{"id":"r","areas":["A1"],"permission":"finance"}"#;

    for (range, edit, given, status) in [
        (open, REMOVED, "[]", EditStatus::Changed),
        (open, RENAMED, "[]", EditStatus::Changed),
        (open_with_lock, REMOVED, "[]", EditStatus::Changed),
        (of_finance, REMOVED, "[]", EditStatus::Refused),
        (of_finance, RENAMED, "[]", EditStatus::Refused),
        (of_finance, OPENED, "[]", EditStatus::Refused),
        (of_finance, REMOVED, r#"["finance"]"#, EditStatus::Changed),
        (of_finance, RENAMED, r#"["finance"]"#, EditStatus::Changed),
    ] {
        let mut workbook = empty();
        protect(&mut workbook, range);
        let write = r#"[{"action":"writeCells","target":"Data!A1","values":1}]"#;
        let written = workbook.edit(edits_from_json(write).unwrap(), &EditOptions::default());
        assert_eq!(written.status, EditStatus::Refused, "{range}");

        let options = EditOptions {
            permissions: sheetwrite_document::from_json(given).unwrap(),
            ..EditOptions::default()
        };
        let edits = edits_from_json(&format!("[{edit}]")).unwrap();
        let result = workbook.edit(edits, &options);

        assert_eq!(
            result.status, status,
            "{edit} on {range} with {given}: {result:?}"
        );
    }
}

/// The user can't undo such an edit, but the own steps have to follow it.
#[test]
fn an_edit_with_a_permission_moves_the_steps_before_it() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "[[1]]");
    let options = EditOptions {
        permissions: sheetwrite_document::from_json(r#"["r9"]"#).unwrap(),
        ..EditOptions::default()
    };
    insert_row_with(&mut workbook, &options);
    assert_eq!(shown(&workbook), ["", "", "1", ""]);

    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "", ""]);
}

#[test]
fn a_late_completing_edit_moves_the_steps_before_it() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!B1", "[[1]]");
    write(&mut workbook, "Data!A1", "[[2]]");
    let options = EditOptions {
        completes: Some(first.version),
        ..EditOptions::default()
    };
    insert_row_with(&mut workbook, &options);

    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "", "1"]);
}

#[test]
fn a_completing_edit_moves_what_can_be_done_again() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!B1", "[[1]]");
    write(&mut workbook, "Data!A1", "[[2]]");
    workbook.undo(&UndoOptions::default());
    let options = EditOptions {
        completes: Some(first.version),
        ..EditOptions::default()
    };
    insert_row_with(&mut workbook, &options);

    workbook.redo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "2", "1"]);
}

#[test]
fn an_undo_for_another_version_changes_nothing_and_can_be_repeated() {
    let mut workbook = empty();
    let before = workbook.version();
    write(&mut workbook, "Data!A1", "[[1]]");
    let options = UndoOptions {
        expected_version: Some(before),
        ..UndoOptions::default()
    };

    let result = workbook.undo(&options);
    assert_eq!(codes(&result), [ProblemCode::WorkbookChanged]);
    assert_eq!(shown(&workbook), ["1", "", "", ""]);

    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["", "", "", ""]);
}

#[test]
fn a_row_that_stays_moves_the_steps_before_it() {
    let mut workbook = empty();
    let options = UndoOptions::default();
    write(&mut workbook, "Data!A1", "[[1]]");
    let inserted = make(&mut workbook, INSERT_ROW_1);
    assert_eq!(inserted.moved_cells.len(), 1);
    write_as_other(&mut workbook, (0, 0), Content::Number(9.0));
    assert_eq!(shown(&workbook), ["9", "", "1", ""]);

    // Without the row, what somebody else wrote there would be gone.
    let refused = workbook.undo(&options);
    assert_eq!(refused.status, EditStatus::Refused);
    assert_eq!(codes(&refused), [ProblemCode::ChangedByOther]);

    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["9", "", "", ""]);
    workbook.redo(&options);
    assert_eq!(shown(&workbook), ["9", "", "1", ""]);
}

#[test]
fn moves_are_undone_and_redone_with_what_they_took_away() {
    for edit in [
        INSERT_ROW_1,
        r#"{"action":"deleteCells","target":"Data!1:1"}"#,
        r#"{"action":"moveCells","source":"Data!A2","startCell":"Data!B1"}"#,
        SORT_DOWN,
    ] {
        let mut workbook = empty();
        write(
            &mut workbook,
            "Data!A1:B2",
            r#"[[1,{"formula":"=A2+1"}],[2,"x"]]"#,
        );
        let before = shown(&workbook);
        make(&mut workbook, edit);
        let after = shown(&workbook);
        assert_ne!(after, before, "{edit}");

        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed, "{edit}: {undone:?}");
        assert_eq!(shown(&workbook), before, "{edit}");
        workbook.redo(&UndoOptions::default());
        assert_eq!(shown(&workbook), after, "{edit}");
    }
}

#[test]
fn an_undo_that_moves_cells_asks_the_locks_too() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "[[1]]");
    make(
        &mut workbook,
        r#"{"action":"moveCells","source":"Data!A1","startCell":"Data!B1"}"#,
    );
    protect(&mut workbook, r#"{"id":"r1","areas":["B1"]}"#);

    let refused = workbook.undo(&skipping());

    assert_eq!(refused.status, EditStatus::Refused);
    assert_eq!(codes(&refused), [ProblemCode::Protected]);
    assert_eq!(shown(&workbook), ["", "1", "", ""]);
}

#[test]
fn a_redo_does_not_write_into_a_pivot_that_somebody_made_since() {
    let (mut store, source, output) = fixture(12);
    store.set_sheet_name(source, "s1", "Data");
    store.set_sheet_name(output, "s2", "Report");
    let mut workbook = workbook_of(store);
    write(&mut workbook, "Report!B2", "[[1]]");
    workbook.undo(&UndoOptions::default());

    make_fixture_pivot(workbook.store_for_old_calls(), source, output);

    let refused = workbook.redo(&UndoOptions::default());

    assert_eq!(refused.status, EditStatus::Refused);
    assert_eq!(codes(&refused), [ProblemCode::PivotOutput]);
}
