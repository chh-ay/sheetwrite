//! Where Ctrl+End goes.

use sheetwrite_document::from_json;

use super::*;

fn last(workbook: &mut Workbook) -> (u32, u32) {
    let sheet_id = SheetId::new("s1").unwrap();
    let cell = workbook.last_filled_cell(&sheet_id).unwrap();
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

#[test]
fn an_emptied_row_of_a_list_with_formats_is_not_the_end() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B3", "1");
    make_bold(&mut workbook, "A1:B3");
    make(
        &mut workbook,
        r#"{"action":"clearCells","target":"Data!A3:B3"}"#,
    );
    assert_eq!(last(&mut workbook), (1, 1));
}

#[test]
fn a_format_alone_does_not_count() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "1");
    make_bold(&mut workbook, "C5");
    let columns =
        r#"[{"firstIndex":3,"lastIndex":3,"settings":{"format":{"font":{"bold":true}}}}]"#;
    let of_sheet = DocumentChanges {
        settings: vec![(
            SheetId::new("s1").unwrap(),
            SettingsChange::Columns(from_json(columns).unwrap()),
        )],
        ..DocumentChanges::default()
    };
    workbook
        .make_confirmed(vec![Change::Document(of_sheet)])
        .unwrap();
    assert_eq!(last(&mut workbook), (0, 0));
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
    let problem = empty().last_filled_cell(&sheet_id).unwrap_err();
    assert_eq!(problem.code, ProblemCode::SheetNotFound);
}
