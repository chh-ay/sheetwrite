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
    let mut workbook = Workbook::new(store);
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
        let mut workbook = Workbook::new(store);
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
    let allowed = r#"{"allowsFormattingCells":true}"#;
    let settings = SettingsChange::Protection(Some(Box::new(from_json(allowed).unwrap())));
    let on_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    let change = Change::Document(on_sheet);
    workbook.store.make_confirmed(&[change]).unwrap();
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

#[test]
fn shape_probe() {
    let edits = [
        ("insert 2", r#"{"action":"insertCells","target":"Data!2:2"}"#),
        ("insert 5", r#"{"action":"insertCells","target":"Data!5:5"}"#),
        ("insert 2 and 5", r#"{"action":"insertCells","target":"Data!2:2,5:5"}"#),
        ("insert 5, then 2, as two edits", r#"{"action":"insertCells","target":"Data!5:5"},{"action":"insertCells","target":"Data!2:2"}"#),
        ("insert 5, then write", r#"{"action":"insertCells","target":"Data!5:5"},{"action":"writeCells","target":"Data!H9","values":1}"#),
        ("delete 1", r#"{"action":"deleteCells","target":"Data!1:1"}"#),
        ("delete 1 and 7", r#"{"action":"deleteCells","target":"Data!1:1,7:7"}"#),
        ("delete 2, then insert 7", r#"{"action":"deleteCells","target":"Data!2:2"},{"action":"insertCells","target":"Data!7:7"}"#),
    ];
    let locks = [
        r#"=Status!$B$1"#,
    ];
    for lock in locks {
        for (name, edit) in edits {
            let mut store = CellStore::new();
            for (id, name) in [("s1", "Data"), ("s2", "Status")] {
                let sheet = store.add_sheet(12, 12);
                store.set_sheet_name(sheet, id, name);
            }
            let mut workbook = Workbook::new(store);
            for row in 1..=12 {
                write(&mut workbook, &format!("Data!A{row}"), &row.to_string());
            }
            for row in 3..=5 {
                write(&mut workbook, &format!("Status!A{row}"), r#""Done""#);
                write(&mut workbook, &format!("Data!H{row}"), r#""Done""#);
            }
            write(&mut workbook, "Status!B1", r#"{"formula":"=ROWS(Data!$A$1:$A$12)=12"}"#);
            let range = format!(r#"{{"id":"r1","areas":["A3:D5"],"lockedWhen":"{lock}"}}"#);
            protect(&mut workbook, &range);
            let open_values = |workbook: &mut Workbook| -> Vec<String> {
                let rows: Vec<usize> = (1..=14)
                    .filter(|row| {
                        let edit = format!(
                            r#"[{{"action":"writeCells","target":"Data!B{row}","values":7}}]"#
                        );
                        let edits = edits_from_json(&edit).unwrap();
                        workbook.check(edits, &EditOptions::default()).status
                            != EditStatus::Refused
                    })
                    .collect();
                let shown = rows.into_iter().map(|row| {
                    workbook.store().get_cell(0, row - 1, 0).num().to_string()
                });
                shown.collect()
            };
            let before = open_values(&mut workbook);
            let list = edits_from_json(&format!("[{edit}]")).unwrap();
            let result = workbook.edit(list, &EditOptions::default());
            let after = open_values(&mut workbook);
            let opened: Vec<_> = ["3", "4", "5"]
                .into_iter()
                .filter(|value| after.contains(&(*value).to_owned()))
                .collect();
            println!(
                "PROBE {lock} | {name}: {:?} {:?} | rows open before {} | content opened {opened:?}",
                result.status,
                result.problems.first().map(|problem| &problem.message),
                before.len(),
            );
        }
    }
}
