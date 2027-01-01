//! Copies and fills that are undone and done again, with their formats.

use sheetwrite_document::{EditStatus, ProblemCode, UndoOptions};

use super::{codes, make, protect, skipping, workbook_of, write, write_as_other};
use crate::store::edits::made_changes::tests::Content;
use crate::store::CellStore;
use crate::workbook::Workbook;

const ROWS: usize = 12;
const COLUMNS: usize = 6;

/// A1:B2 is filled and bold. D1:F6 holds other values in italics.
fn filled() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLUMNS, ROWS);
    store.set_sheet_name(sheet, "s1", "Data");
    let short = store.add_sheet(2, 4);
    store.set_sheet_name(short, "s2", "Short");

    let mut workbook = workbook_of(store);
    write(
        &mut workbook,
        "Data!A1:B2",
        r#"[[1.5,"x"],[2,{"formula":"=A2*2"}]]"#,
    );
    write(&mut workbook, "Data!D1:F6", "7");
    write(&mut workbook, "Data!C1:C12", "9");
    write(&mut workbook, "Short!A1:A2", "[[1],[2]]");
    set_style(
        &mut workbook,
        "Data!A1:B2",
        r#"{"font":{"bold":true},"numberFormat":{"code":"0.00"}}"#,
    );
    set_style(&mut workbook, "Data!C1:F12", r#"{"font":{"italic":true}}"#);
    workbook
}

fn set_style(workbook: &mut Workbook, target: &str, style: &str) {
    let edit = format!(r#"{{"action":"setCellStyle","target":"{target}","style":{style}}}"#);
    make(workbook, &edit);
}

/// What a cell of "Data" holds, and its format.
fn cell(workbook: &Workbook, row: usize, column: usize) -> String {
    let store = workbook.store();
    let cell = store.get_cell(0, row, column);
    let formula = store.formula_source(0, row, column);
    let style = store.styles_as_json(&[cell.style()]);
    format!("{} {:?} {formula:?} {style}", cell.num(), cell.string())
}

fn cells(workbook: &Workbook) -> Vec<String> {
    let places = (0..ROWS).flat_map(|row| (0..COLUMNS).map(move |column| (row, column)));
    places
        .map(|(row, column)| cell(workbook, row, column))
        .collect()
}

#[test]
fn copies_and_fills_are_undone_and_redone_with_their_formats() {
    for edit in [
        r#"{"action":"copyCells","source":"Data!A1:B2","target":"Data!D1"}"#,
        r#"{"action":"copyCells","source":"Data!A1:B2","target":"Data!D1:E6"}"#,
        r#"{"action":"copyCells","source":"Data!A1:B2","target":"Data!D1","parts":["values","numberFormats"]}"#,
        r#"{"action":"copyCells","source":"Data!A1:B2","target":"Data!D1","parts":["styles"]}"#,
        r#"{"action":"fillCells","source":"Data!A1:B2","target":"Data!A3:B8"}"#,
        r#"{"action":"fillCells","source":"Data!A1:A2","target":"Data!A3:A6","fill":"series"}"#,
        // It empties the rows that the shorter sheet doesn't have.
        r#"{"action":"copyCells","source":"Short!A:A","target":"Data!C:C"}"#,
    ] {
        let mut workbook = filled();
        let before = cells(&workbook);
        make(&mut workbook, edit);
        let after = cells(&workbook);
        assert_ne!(before, after, "{edit}");

        for _ in 0..2 {
            let undone = workbook.undo(&UndoOptions::default());
            assert_eq!(
                (undone.status, codes(&undone)),
                (EditStatus::Changed, vec![]),
                "{edit}"
            );
            assert_eq!(cells(&workbook), before, "{edit}");
            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(
                (redone.status, codes(&redone)),
                (EditStatus::Changed, vec![]),
                "{edit}"
            );
            assert_eq!(cells(&workbook), after, "{edit}");
        }
    }
}

#[test]
fn a_repeated_format_ends_where_the_target_does() {
    // Three rows are repeated over eight, so the last time only two of them fit.
    for (source, first, target, others) in
        [("A1:A3", 0, "A4:A11", 3..11), ("A10:A12", 9, "A2:A9", 1..9)]
    {
        let mut workbook = filled();
        let [bold, italic] = [first + 1, first + 2].map(|row| format!("Data!A{row}"));
        set_style(&mut workbook, "Data!A1:A12", r#"{"font":{"size":14}}"#);
        set_style(&mut workbook, &bold, r#"{"font":{"bold":true,"size":9}}"#);
        set_style(
            &mut workbook,
            &italic,
            r#"{"font":{"italic":true,"size":8}}"#,
        );
        let style = |book: &Workbook, row| book.store().get_cell(0, row, 0).style();
        let of_source = [first, first + 1, first + 2].map(|row| style(&workbook, row));

        make(
            &mut workbook,
            &format!(
                r#"{{"action":"fillCells","source":"Data!{source}","target":"Data!{target}"}}"#
            ),
        );
        for row in others {
            assert_eq!(
                style(&workbook, row),
                of_source[row % 3],
                "{target}, row {row}"
            );
        }
    }
}

#[test]
fn a_fill_is_undone_around_what_somebody_else_wrote() {
    let mut workbook = filled();
    let before = cells(&workbook);
    make(
        &mut workbook,
        r#"{"action":"fillCells","source":"Data!A1","target":"Data!A3:A6"}"#,
    );
    let after = cells(&workbook);
    write_as_other(&mut workbook, (3, 0), Content::Number(8.0));
    let theirs = cell(&workbook, 3, 0);

    let with_theirs = |mut cells: Vec<String>| {
        cells[3 * COLUMNS].clone_from(&theirs);
        cells
    };
    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    // Only the value is theirs, so the format from before the fill comes back.
    let old_format = before[3 * COLUMNS].split_once('[').unwrap().1.to_owned();
    let mut expected = before;
    expected[3 * COLUMNS] = format!("{}[{old_format}", theirs.split_once('[').unwrap().0);
    assert_eq!(cells(&workbook), expected);

    workbook.redo(&UndoOptions::default());
    assert_eq!(cells(&workbook), with_theirs(after));
}

#[test]
fn the_undo_of_a_paste_leaves_values_and_formats_that_are_locked_since() {
    let mut workbook = filled();
    let before = cells(&workbook);
    make(
        &mut workbook,
        r#"{"action":"copyCells","source":"Data!A1:B1","target":"Data!D1"}"#,
    );
    let after = cells(&workbook);
    protect(&mut workbook, r#"{"id":"r1","areas":["E1:E6"]}"#);

    let refused = workbook.undo(&UndoOptions::default());
    assert_eq!(refused.status, EditStatus::Refused);
    assert_eq!(cells(&workbook), after);

    assert_eq!(workbook.undo(&skipping()).status, EditStatus::Changed);
    for (index, now) in cells(&workbook).iter().enumerate() {
        let is_locked = index % COLUMNS == 4;
        let expected = if is_locked { &after } else { &before };
        assert_eq!(*now, expected[index], "cell {index}");
    }
}
