//! A closed cell opens only through cells that the person may write.

use sheetwrite_document::from_json;

use super::undo::{protect_sheet, put_on_sheet};
use super::*;

const SORT_STATUS: &str = r#"{"action":"sortRows","target":"Status!A1:B4","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":false}]}"#;
const WRITE_ROW_1: &str = r#"{"action":"writeCells","target":"Data!A1","values":7}"#;
const UNLOCK_A1: &str =
    r#"{"action":"setCellStyle","target":"Data!A1","style":{"protection":{"locked":false}}}"#;
const CLEAR_STYLE_OF_A1: &str = r#"{"action":"clearCells","target":"Data!A1","parts":["styles"]}"#;

/// Numbers in Data!A1:A4 and a state for each of these rows in "Status", where the rows that
/// are done are locked. Data!H1:H4 is closed and repeats the states.
fn with_status() -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Status")] {
        let sheet = store.add_sheet(8, 12);
        store.set_sheet_name(sheet, id, name);
    }
    let mut workbook = Workbook::new(store, Opening::new(1));
    write(&mut workbook, "Data!A1:A4", "[[1],[2],[3],[4]]");
    let states = r#"[["Done",1],["Active",2],["Waiting",3],["Active",4]]"#;
    write(&mut workbook, "Status!A1:B4", states);
    let repeated = [1, 2, 3, 4].map(|row| format!(r#"[{{"formula":"=Status!$A{row}"}}]"#));
    let column = format!("[{}]", repeated.join(","));
    write(&mut workbook, "Data!H1:H4", &column);

    let done = r#"{"id":"r2","areas":["A1:B12"],"lockedWhen":"=$A1=\"Done\""}"#;
    put_on_sheet(&mut workbook, "s2", "protectedRange", done);
    protect(&mut workbook, r#"{"id":"r3","areas":["H1:H12"]}"#);
    workbook
}

fn status_of(workbook: &mut Workbook, edits: &str) -> EditStatus {
    let list = edits_from_json(&format!("[{edits}]")).unwrap();
    workbook.edit(list, &EditOptions::default()).status
}

fn number_in_a1(workbook: &Workbook) -> String {
    workbook.store().get_cell(0, 0, 0).num().to_string()
}

#[test]
fn a_sort_of_closed_states_opens_no_row_that_they_lock() {
    for lock in [r#"=Status!$A1=\"Done\""#, r#"=$H1=\"Done\""#] {
        let range = format!(r#"{{"id":"r1","areas":["A1:D12"],"lockedWhen":"{lock}"}}"#);
        let mut workbook = with_status();
        protect(&mut workbook, &range);

        let both = format!("{SORT_STATUS},{WRITE_ROW_1}");
        for edits in [SORT_STATUS, &both, WRITE_ROW_1] {
            let status = status_of(&mut workbook, edits);
            assert_eq!(status, EditStatus::Refused, "{lock}: {edits}");
        }
        assert_eq!(number_in_a1(&workbook), "1");

        let of_the_others = SORT_STATUS.replace("A1:B4", "A2:B4");
        let sorted = status_of(&mut workbook, &of_the_others);
        assert_eq!(sorted, EditStatus::Changed, "{lock}");
    }
}

/// Row 1 is done, and its state is locked together with F1:G1.
#[test]
fn a_sort_of_the_states_beside_the_rows_opens_none_of_them() {
    let mut workbook = empty();
    let rows = r#"[[1,"","","","","",9,"Done"],[2,"","","","","",8,"Open"]]"#;
    write(&mut workbook, "Data!A1:H2", rows);
    for (id, areas) in [("r1", "A1:D4"), ("r2", "F1:H4")] {
        let range = format!(r#"{{"id":"{id}","areas":["{areas}"],"lockedWhen":"=$H1=\"Done\""}}"#);
        protect(&mut workbook, &range);
    }

    let sort = |cells: &str| {
        let by_number = SORT_STATUS.replace(r#""A""#, r#""G""#);
        by_number.replace("Status!A1:B4", cells)
    };
    let alone = status_of(&mut workbook, &sort("Data!F1:H2"));
    assert_eq!(alone, EditStatus::Refused);
    let with_the_rows = status_of(&mut workbook, &sort("Data!A1:H2"));
    assert_eq!(with_the_rows, EditStatus::Changed);
    assert_eq!(number_in_a1(&workbook), "2");
}

/// Rows 2 and 4 are done, and would trade their first two cells. Each cell would be as closed as
/// before, so the comparison of the locks doesn't see it.
#[test]
fn a_sort_of_some_columns_mixes_no_locked_rows() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A2:C4", r#"[[1,1,1],[2,2,2],[3,3,3]]"#);
    write(
        &mut workbook,
        "Data!H2:H4",
        r#"[["Done"],["Open"],["Done"]]"#,
    );
    let range = r#"{"id":"r1","areas":["A2:C4"],"lockedWhen":"=$H2=\"Done\""}"#;
    protect(&mut workbook, range);

    for (cells, expected) in [
        ("Data!A2:B4", EditStatus::Refused),
        ("Data!A2:C4", EditStatus::Refused),
        ("Data!A2:H4", EditStatus::Changed),
    ] {
        let sort = SORT_STATUS
            .replace("Status!A1:B4", cells)
            .replace(r#""isDescending":false"#, r#""isDescending":true"#);
        assert_eq!(status_of(&mut workbook, &sort), expected, "{cells}");
        for row in 1..4 {
            let held = [0, 1, 2].map(|column| workbook.store().get_cell(0, row, column).num());
            assert_eq!(held, [held[0]; 3], "{cells}");
        }
    }
}

/// The person has sorted the states with their own locks. Since then, they lock rows of Data.
#[test]
fn an_undone_sort_of_states_opens_no_row_that_they_lock_since() {
    let mut workbook = with_status();
    let by_number = SORT_STATUS.replace(r#""A""#, r#""B""#);
    let down = by_number.replace(r#""isDescending":false"#, r#""isDescending":true"#);
    make(&mut workbook, &down);
    // "Done" is in row 4 now.
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["A1:D12"],"lockedWhen":"=Status!$A1=\"Done\""}"#,
    );
    let row_4 = WRITE_ROW_1.replace("A1", "A4");
    assert_eq!(status_of(&mut workbook, &row_4), EditStatus::Refused);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused, "{undone:?}");
    assert_eq!(status_of(&mut workbook, &row_4), EditStatus::Refused);
}

/// Row 5 is open while the cells come. The range still covers them.
#[test]
fn cells_that_come_to_an_open_row_are_locked_with_it() {
    for edit in [
        r#"{"action":"moveCells","source":"Data!A10:H10","startCell":"Data!A5"}"#,
        r#"{"action":"copyCells","source":"Data!A10:H10","target":"Data!A5"}"#,
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 12);
        store.set_sheet_name(sheet, "s1", "Data");
        let mut workbook = Workbook::new(store, Opening::new(1));
        write(&mut workbook, "Data!A10:H10", "1");
        let range = r#"{"id":"r1","areas":["A1:D6"],"lockedWhen":"=$H1=\"Done\""}"#;
        protect(&mut workbook, range);

        make(&mut workbook, edit);
        write(&mut workbook, "Data!H5", r#""Done""#);

        let row_5 = WRITE_ROW_1.replace("A1", "A5");
        let status = status_of(&mut workbook, &row_5);
        assert_eq!(status, EditStatus::Refused, "{edit}");
    }
}

/// Formats may still be changed, only not what locks a cell.
fn protect_since(workbook: &mut Workbook) {
    protect_with(workbook, "s1", r#"{"allowsFormattingCells":true}"#);
}

fn protect_with(workbook: &mut Workbook, sheet_id: &str, allowed: &str) {
    let settings = SettingsChange::Protection(Some(Box::new(from_json(allowed).unwrap())));
    let on_sheet = DocumentChanges {
        settings: vec![(SheetId::new(sheet_id).unwrap(), settings)],
        ..DocumentChanges::default()
    };
    let change = Change::Document(on_sheet);
    workbook
        .store_for_old_calls()
        .make_confirmed(&[change])
        .unwrap();
}

#[test]
fn neither_undo_nor_redo_unlocks_a_cell_of_a_protected_sheet() {
    let options = UndoOptions::default();

    let mut undone = empty();
    make(&mut undone, UNLOCK_A1);
    make(&mut undone, CLEAR_STYLE_OF_A1);
    protect_since(&mut undone);
    assert_eq!(undone.undo(&options).status, EditStatus::Refused);
    assert_eq!(status_of(&mut undone, WRITE_ROW_1), EditStatus::Refused);

    let mut redone = empty();
    make(&mut redone, UNLOCK_A1);
    redone.undo(&options);
    protect_since(&mut redone);
    assert_eq!(redone.redo(&options).status, EditStatus::Refused);
    assert_eq!(status_of(&mut redone, WRITE_ROW_1), EditStatus::Refused);
}

/// The person's own edit locked the cell when the sheet was protected already.
#[test]
fn an_undo_opens_a_cell_that_its_own_edit_locked() {
    let mut workbook = empty();
    make(&mut workbook, UNLOCK_A1);
    protect_sheet(&mut workbook);
    make(&mut workbook, CLEAR_STYLE_OF_A1);
    assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Changed);
}

/// H1 is closed and reads the name `State`, which is F1, and A1 is locked by what H1 says.
fn with_lock_behind_a_name() -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!F1:F2", r#"[["Done"],["Done"]]"#);
    put_on_sheet(&mut workbook, "s1", "name", &state_in("F1"));
    write(&mut workbook, "Data!H1", r#"{"formula":"=State"}"#);
    protect(&mut workbook, r#"{"id":"r1","areas":["F1:H1"]}"#);
    let lock = r#"{"id":"r2","areas":["A1:C1"],"lockedWhen":"=$H1=\"Done\""}"#;
    protect(&mut workbook, lock);
    assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);
    workbook
}

fn state_in(cell: &str) -> String {
    format!(
        r#"{{"id":"n","name":"State","target":{{"cells":{{"sheetId":"s1","area":"{cell}"}}}}}}"#
    )
}

fn move_state_to(cell: &str) -> String {
    let fields = format!(r#"{{"target":{{"cells":{{"sheetId":"s1","area":"{cell}"}}}}}}"#);
    format!(
        r#"{{"action":"setObject","sheetName":"Data","type":"name","id":"n","object":{fields}}}"#
    )
}

#[test]
fn no_changed_name_opens_a_cell_that_is_locked_through_it() {
    let to_empty = move_state_to("G9");
    for edits in [to_empty.clone(), format!("{to_empty},{WRITE_ROW_1}")] {
        let mut workbook = with_lock_behind_a_name();

        let status = status_of(&mut workbook, &edits);

        assert_eq!(status, EditStatus::Refused, "{edits}");
        assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);
        let still_done = status_of(&mut workbook, &move_state_to("F2"));
        assert_eq!(still_done, EditStatus::Changed);
    }
}

/// As above, but H1 counts the rows of a table.
#[test]
fn no_changed_table_opens_a_cell_that_is_locked_through_it() {
    for edit in [
        r#"{"action":"resizeTable","name":"Sales","target":"Data!F1:F2"}"#,
        r#"{"action":"writeCells","target":"Data!F1","values":"Other"}"#,
        r#"{"action":"tableToCells","name":"Sales"}"#,
    ] {
        let mut workbook = empty();
        write(
            &mut workbook,
            "Data!F1:F3",
            r#"[["State"],["Done"],["Done"]]"#,
        );
        let table =
            r#"{"id":"t","name":"Sales","area":"F1:F3","columns":[{"id":"a","name":"State"}]}"#;
        put_on_sheet(&mut workbook, "s1", "table", table);
        write(
            &mut workbook,
            "Data!H1",
            r#"{"formula":"=COUNTA(Sales[State])"}"#,
        );
        protect(&mut workbook, r#"{"id":"r1","areas":["F1:H3"]}"#);
        protect(
            &mut workbook,
            r#"{"id":"r2","areas":["A1:C1"],"lockedWhen":"=$H1=2"}"#,
        );
        assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);

        assert_eq!(
            status_of(&mut workbook, edit),
            EditStatus::Refused,
            "{edit}"
        );
        assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);
    }
}

#[test]
fn an_undone_name_opens_only_what_its_own_edit_closed() {
    for is_closed_by_other in [false, true] {
        let mut workbook = with_lock_behind_a_name();
        write(&mut workbook, "Data!F2:F3", r#"[["Open"],["Open"]]"#);
        put_on_sheet(&mut workbook, "s1", "name", &state_in("F2"));
        assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Changed);
        if is_closed_by_other {
            make(&mut workbook, &move_state_to("F3"));
            write_as_other(&mut workbook, (2, 5), Content::Text("Done"));
        } else {
            make(&mut workbook, &move_state_to("F1"));
        }
        assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);

        let undone = workbook.undo(&UndoOptions::default());

        let expected = if is_closed_by_other {
            EditStatus::Refused
        } else {
            EditStatus::Changed
        };
        assert_eq!(undone.status, expected, "{undone:?}");
        let another_value = WRITE_ROW_1.replace('7', "8");
        assert_eq!(status_of(&mut workbook, &another_value), expected);
    }
}

/// D1 is closed and repeats B1, which the owner has left open. The locks count as they stand
/// before an edit, so opening the row and writing to it takes two of them.
#[test]
fn whoever_may_write_what_a_lock_reads_can_open_it() {
    let mut workbook = empty();
    write(&mut workbook, "Data!B1", r#""Done""#);
    write(&mut workbook, "Data!D1", r#"{"formula":"=B1"}"#);
    protect(&mut workbook, r#"{"id":"r2","areas":["D1"]}"#);
    let range = r#"{"id":"r1","areas":["A1"],"lockedWhen":"=$D1=\"Done\""}"#;
    protect(&mut workbook, range);

    let at_once = r#"{"action":"writeCells","target":"Data!A1:B1","values":[[7,"Open"]]}"#;
    assert_eq!(status_of(&mut workbook, at_once), EditStatus::Refused);

    write(&mut workbook, "Data!B1", r#""Open""#);
    assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Changed);
}

/// Row 4 is closed while the first rows of the sheet are 12. The place further down goes first,
/// and alone it may open the row: then the other one would find it open.
#[test]
fn an_edit_in_several_places_is_asked_as_a_whole() {
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A7:B9","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}}]"#;
    for (edit, has_table) in [
        (r#"{"action":"insertCells","target":"Data!2:2"}"#, false),
        (r#"{"action":"insertCells","target":"Data!2:2,5:5"}"#, false),
        (r#"{"action":"insertCells","target":"Data!2:2,8:8"}"#, false),
        (r#"{"action":"deleteCells","target":"Data!1:1"}"#, false),
        (r#"{"action":"deleteCells","target":"Data!1:1,7:7"}"#, false),
        // The closed row itself.
        (r#"{"action":"deleteCells","target":"Data!4:4,7:7"}"#, false),
        // The table keeps its last row, so row 8 is only cleared.
        (r#"{"action":"deleteCells","target":"Data!1:1,8:9"}"#, true),
    ] {
        let mut store = CellStore::new();
        for (id, name) in [("s1", "Data"), ("s2", "Status")] {
            let sheet = store.add_sheet(8, 12);
            store.set_sheet_name(sheet, id, name);
        }
        let mut workbook = Workbook::new(store, Opening::new(1));
        let is_twelve = r#"{"formula":"=ROWS(Data!$A$1:$A$12)=12"}"#;
        write(&mut workbook, "Status!B1", is_twelve);
        if has_table {
            let answer = workbook.store_for_old_calls().change_objects(table);
            assert!(!answer.contains("\"code\""), "{answer}");
        }
        protect(
            &mut workbook,
            r#"{"id":"r1","areas":["A4:D4"],"lockedWhen":"=Status!$B$1"}"#,
        );

        let list = edits_from_json(&format!("[{edit}]")).unwrap();
        let refused = workbook.edit(list, &EditOptions::default());
        assert_eq!(codes(&refused), [ProblemCode::Locked], "{edit}");
        assert_eq!(refused.status, EditStatus::Refused, "{edit}");
        let still = status_of(&mut workbook, &WRITE_ROW_1.replace("A1", "A4"));
        assert_eq!(still, EditStatus::Refused, "{edit}");
    }
}

/// The deleted rows turn formulas of Data into errors, and those close its rows 2 and 4.
#[test]
fn an_undo_opens_the_rows_that_its_own_edit_closed_on_another_sheet() {
    let locked_rows = |workbook: &mut Workbook| {
        [1, 2, 3, 4].map(|row| {
            let write = WRITE_ROW_1.replace("A1", &format!("A{row}"));
            let list = edits_from_json(&format!("[{write}]")).unwrap();
            workbook.check(list, &EditOptions::default()).status == EditStatus::Refused
        })
    };
    let delete = |rows: &str| format!(r#"{{"action":"deleteCells","target":"Status!{rows}"}}"#);
    let typed = r#"{"action":"writeCells","target":"Data!F1","values":5}"#;
    for edits in [
        delete("2:2"),
        delete("4:4"),
        delete("2:2,4:4"),
        // One step for all edits of a list.
        format!("{},{}", delete("4:4"), delete("2:2")),
        format!("{},{}", delete("2:2"), delete("3:3")),
        format!("{typed},{}", delete("2:2")),
        format!("{},{typed},{}", delete("4:4"), delete("2:2")),
    ] {
        let mut workbook = with_status();
        let range = r#"{"id":"r1","areas":["A1:D12"],"lockedWhen":"=$H1=\"Done\""}"#;
        protect(&mut workbook, range);
        // So that a closed state moves, too.
        write(&mut workbook, "Status!A3", r#""Done""#);
        let before = locked_rows(&mut workbook);

        make(&mut workbook, &edits);
        let after = locked_rows(&mut workbook);
        assert_ne!(after, before, "{edits}");

        for _ in 0..2 {
            let undone = workbook.undo(&UndoOptions::default());
            assert_eq!(undone.status, EditStatus::Changed, "{edits}: {undone:?}");
            assert_eq!(locked_rows(&mut workbook), before, "{edits}");
            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(redone.status, EditStatus::Changed, "{edits}: {redone:?}");
            assert_eq!(locked_rows(&mut workbook), after, "{edits}");
        }
    }
}

/// Undone, the sort of the states is made again only while it opens no row of Data.
#[test]
fn a_redo_opens_no_row_that_somebody_else_has_closed_since() {
    let mut workbook = with_status();
    let by_number = SORT_STATUS.replace(r#""A""#, r#""B""#);
    let down = by_number.replace(r#""isDescending":false"#, r#""isDescending":true"#);
    make(&mut workbook, &down);
    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    // "Done" is in row 1 again.
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["A1:D12"],"lockedWhen":"=Status!$A1=\"Done\""}"#,
    );

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Refused, "{redone:?}");
    assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);
}

/// Without the blank column G, row 2 is closed. So the person's own undo may open it, but not
/// once somebody else has written the states.
#[test]
fn an_undo_leaves_a_row_closed_that_somebody_else_has_written_to() {
    for is_written_by_other in [false, true] {
        let mut workbook = empty();
        write(&mut workbook, "Data!F2", "1");
        write(&mut workbook, "Data!H2", "3");
        let range = r#"{"id":"r1","areas":["A2:H2"],"lockedWhen":"=COUNTBLANK($F2:$H2)=0"}"#;
        protect(&mut workbook, range);
        let row_2 = WRITE_ROW_1.replace("A1", "A2");
        make(
            &mut workbook,
            r#"{"action":"deleteCells","target":"Data!G:G"}"#,
        );
        assert_eq!(status_of(&mut workbook, &row_2), EditStatus::Refused);
        if is_written_by_other {
            write_as_other(&mut workbook, (1, 5), Content::Number(5.0));
        }

        let undone = workbook.undo(&UndoOptions::default());

        let expected = if is_written_by_other {
            EditStatus::Refused
        } else {
            EditStatus::Changed
        };
        assert_eq!(undone.status, expected, "{undone:?}");
        assert_eq!(status_of(&mut workbook, &row_2), expected);
    }
}

/// As in Excel, only the cell of the formula has to be open. Nobody writes its results.
#[test]
fn a_formula_in_an_open_cell_fills_closed_ones() {
    let mut in_range = empty();
    protect(&mut in_range, r#"{"id":"r1","areas":["A2:A4"]}"#);
    let mut on_protected_sheet = empty();
    make(&mut on_protected_sheet, UNLOCK_A1);
    protect_sheet(&mut on_protected_sheet);

    for mut workbook in [in_range, on_protected_sheet] {
        write(&mut workbook, "Data!A1", r#"{"formula":"=SEQUENCE(4)"}"#);

        let shown = [0, 1, 2, 3].map(|row| workbook.store().get_cell(0, row, 0).num());
        assert_eq!(shown, [1.0, 2.0, 3.0, 4.0]);
        let typed = WRITE_ROW_1.replace("A1", "A3");
        assert_eq!(status_of(&mut workbook, &typed), EditStatus::Refused);
    }
}

/// The states are calculated, so the locks are compared. The new row has no state.
#[test]
fn a_row_can_be_inserted_between_locked_ones() {
    let mut workbook = with_status();
    write(&mut workbook, "Status!A2", r#""Done""#);
    let range = r#"{"id":"r1","areas":["A1:D12"],"lockedWhen":"=$H1=\"Done\""}"#;
    protect(&mut workbook, range);

    let insert = r#"{"action":"insertCells","target":"Data!2:2"}"#;
    assert_eq!(status_of(&mut workbook, insert), EditStatus::Changed);

    let locked = [1, 2, 3, 4].map(|row| {
        let write = WRITE_ROW_1.replace("A1", &format!("A{row}"));
        status_of(&mut workbook, &write) == EditStatus::Refused
    });
    assert_eq!(locked, [true, false, true, false]);
}

/// The other sheet is protected and allows new rows. Its fifth cell says "Done".
#[test]
fn a_row_above_locked_cells_of_another_sheet_opens_none() {
    let mut workbook = with_status();
    write(
        &mut workbook,
        "Data!G1",
        r#"{"formula":"=INDEX(Status!$B:$B,4)"}"#,
    );
    let range = r#"{"id":"r1","areas":["A1:D1"],"lockedWhen":"=$G1=4"}"#;
    protect(&mut workbook, range);
    protect_with(&mut workbook, "s2", r#"{"allowsInsertingRows":true}"#);

    let insert = r#"{"action":"insertCells","target":"Status!2:2"}"#;
    assert_eq!(status_of(&mut workbook, insert), EditStatus::Refused);
    assert_eq!(status_of(&mut workbook, WRITE_ROW_1), EditStatus::Refused);
}

/// Each cell is locked by its own content, and column B shows the other sheet.
#[test]
fn a_lock_that_reads_each_cell_itself_is_compared_in_all_columns() {
    let mut workbook = with_status();
    write(&mut workbook, "Data!B1", r#"{"formula":"=Status!$A1"}"#);
    let range = r#"{"id":"r1","areas":["A1:B4"],"lockedWhen":"=A1=\"Done\""}"#;
    protect(&mut workbook, range);

    assert_eq!(status_of(&mut workbook, SORT_STATUS), EditStatus::Refused);
}

/// 3,000 rows, of which the first 2,900 are locked, change places with each other.
#[test]
fn a_sort_of_thousands_of_locked_rows_is_followed_row_by_row() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 3_000);
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_mutation();
    for row in 0..3_000_u32 {
        let place = usize::try_from(row).unwrap();
        store.set_number(sheet, place, 0, f64::from(row * 997 % 3_000), 0);
        store.set_formula(sheet, place, 7, "=1=1", 0);
        if row >= 2_900 {
            store.set_formula(sheet, place, 7, "=1=2", 0);
        }
    }
    store.commit_sources();
    let mut workbook = Workbook::new(store, Opening::new(1));
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["A1:H3000"],"lockedWhen":"=$H1"}"#,
    );

    let sort = SORT_STATUS.replace("Status!A1:B4", "Data!A1:H3000");
    assert_eq!(status_of(&mut workbook, &sort), EditStatus::Changed);
}

/// The states are closed with the rows that they lock. A lock over several columns or rows grows
/// with what comes into them.
#[test]
fn no_whole_line_opens_a_row_whose_lock_reads_over_several_cells() {
    let over_columns = [
        "=COUNTBLANK($F2:$H2)=0",
        "=MATCH(3,$F2:$H2,0)=3",
        "=VLOOKUP(1,$F2:$H2,3,FALSE)=3",
    ];
    let over_rows = ["=COUNTBLANK($G$2:$G$4)=0"];
    let columns = [
        r#"{"action":"insertCells","target":"Data!G:G"}"#,
        r#"{"action":"moveCells","source":"Data!J:J","startCell":"Data!G1","destinationMode":"insert"}"#,
    ];
    let rows = [
        r#"{"action":"insertCells","target":"Data!3:3"}"#,
        r#"{"action":"moveCells","source":"Data!9:9","startCell":"Data!A3","destinationMode":"insert"}"#,
    ];
    for (locks, edits) in [(&over_columns[..], columns), (&over_rows[..], rows)] {
        for (lock, edit) in locks.iter().flat_map(|lock| edits.map(|edit| (lock, edit))) {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(12, 12);
            store.set_sheet_name(sheet, "s1", "Data");
            let mut workbook = Workbook::new(store, Opening::new(1));
            write(&mut workbook, "Data!F2:H2", "[[1,2,3]]");
            write(&mut workbook, "Data!G3:G4", "[[1],[1]]");
            let range = format!(r#"{{"id":"r1","areas":["A2:H4"],"lockedWhen":"{lock}"}}"#);
            protect(&mut workbook, &range);
            let row_2 = WRITE_ROW_1.replace("A1", "A2");
            assert_eq!(
                status_of(&mut workbook, &row_2),
                EditStatus::Refused,
                "{lock}"
            );

            let status = status_of(&mut workbook, edit);

            assert_eq!(status, EditStatus::Refused, "{lock}: {edit}");
            assert_eq!(
                status_of(&mut workbook, &row_2),
                EditStatus::Refused,
                "{lock}: {edit}"
            );
        }
    }
}

/// The deleted column was blank. Since then somebody else has filled the last state.
#[test]
fn an_undone_deletion_of_a_column_opens_no_row_that_is_closed_since() {
    let mut workbook = empty();
    write(&mut workbook, "Data!H2", "3");
    let range = r#"{"id":"r1","areas":["A2:H2"],"lockedWhen":"=COUNTBLANK($F2:$H2)=0"}"#;
    protect(&mut workbook, range);
    let delete = r#"{"action":"deleteCells","target":"Data!G:G"}"#;
    assert_eq!(status_of(&mut workbook, delete), EditStatus::Changed);
    write_as_other(&mut workbook, (1, 5), Content::Number(1.0));
    let row_2 = WRITE_ROW_1.replace("A1", "A2");
    assert_eq!(status_of(&mut workbook, &row_2), EditStatus::Refused);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused, "{undone:?}");
    assert_eq!(status_of(&mut workbook, &row_2), EditStatus::Refused);
}
