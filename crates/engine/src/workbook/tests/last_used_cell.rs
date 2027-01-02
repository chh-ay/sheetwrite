//! Where Ctrl+End goes.

use sheetwrite_document::from_json;

use super::*;

fn last(workbook: &mut Workbook) -> (u32, u32) {
    let sheet_id = SheetId::new("s1").unwrap();
    let cell = workbook.last_used_cell(&sheet_id).unwrap();
    (cell.row.index(), cell.col.index())
}

fn make_bold(workbook: &mut Workbook, target: &str) {
    let edit = format!(
        r#"{{"action":"setCellStyle","target":"Data!{target}","style":{{"font":{{"bold":true}}}}}}"#
    );
    make(workbook, &edit);
}

#[test]
fn the_last_row_and_the_last_column_count_each_for_itself() {
    let mut workbook = empty();
    assert_eq!(last(&mut workbook), (0, 0));
    write(&mut workbook, "Data!C1", "1");
    write(&mut workbook, "Data!A6", "1");
    assert_eq!(last(&mut workbook), (5, 2));
    write(&mut workbook, "Data!D3", "1");
    assert_eq!(last(&mut workbook), (5, 3));
}

/// Excel goes back only when the workbook is saved.
#[test]
fn an_emptied_cell_counts_only_with_a_format() {
    let empty_last_row = r#"{"action":"clearCells","target":"Data!A3:B3"}"#;
    let mut plain = empty();
    write(&mut plain, "Data!A1:B3", "1");
    make(&mut plain, empty_last_row);
    assert_eq!(last(&mut plain), (1, 1));

    let mut formatted = empty();
    write(&mut formatted, "Data!A1:B3", "1");
    make_bold(&mut formatted, "A1:B3");
    make(&mut formatted, empty_last_row);
    assert_eq!(last(&mut formatted), (2, 1));
}

/// Recorded in Excel, as the next one.
#[test]
fn a_blank_cell_with_a_format_counts() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B3", "1");
    make_bold(&mut workbook, "C8");
    assert_eq!(last(&mut workbook), (7, 2));
}

/// The sheet has cells for 4 columns. Recorded in Excel: E gives E3, E:XFD gives D3, and all
/// columns give B3.
#[test]
fn a_format_of_whole_columns_counts_for_the_columns_and_not_for_their_rows() {
    for (first, end, expected) in [(4, 4, 4), (4, 16_383, 3), (0, 16_383, 1)] {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:B3", "1");
        let bold = r#"{"format":{"font":{"bold":true}}}"#;
        let columns = format!(r#"[{{"firstIndex":{first},"lastIndex":{end},"settings":{bold}}}]"#);
        let of_sheet = DocumentChanges {
            settings: vec![(
                SheetId::new("s1").unwrap(),
                SettingsChange::Columns(from_json(&columns).unwrap()),
            )],
            ..DocumentChanges::default()
        };
        workbook
            .make_confirmed(vec![Change::Document(of_sheet)])
            .unwrap();
        assert_eq!(last(&mut workbook), (2, expected), "{first} to {end}");
    }
}

#[test]
fn cells_that_a_formula_fills_count() {
    let mut workbook = empty();
    write(&mut workbook, "Data!B2", r#"{"formula":"=SEQUENCE(3,2)"}"#);
    assert_eq!(last(&mut workbook), (3, 2));
}

#[test]
fn a_missing_sheet_is_told() {
    let sheet_id = SheetId::new("s9").unwrap();
    let problem = empty().last_used_cell(&sheet_id).unwrap_err();
    assert_eq!(problem.code, ProblemCode::SheetNotFound);
}
