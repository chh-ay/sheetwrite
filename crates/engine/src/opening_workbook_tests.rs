use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{
    edits_from_json, from_json, ColumnPatch, DocumentChanges, DocumentRefusal, EditOptions,
    LineRuns, Opening, ProblemCode, SettingsChange, SheetId, SheetProtection, Style,
};

use crate::opening_workbook::OpeningWorkbook;
use crate::store::CellStore;
use crate::workbook::Workbook;

const UNLOCKED: &str = r#"{"protection":{"locked":false}}"#;

/// The settings of the sheet with this id: it is protected, and its column C is unlocked.
fn protected(id: &str) -> DocumentChanges {
    let sheet_id = SheetId::new(id).unwrap();
    let protection: SheetProtection = from_json("{}").unwrap();
    let column: ColumnPatch = from_json(&format!(r#"{{"format":{UNLOCKED}}}"#)).unwrap();
    let third = Lines::new(Axis::Column, 2, 1).unwrap();
    let columns = LineRuns::new([(third, column)]).unwrap();
    DocumentChanges {
        settings: vec![
            (sheet_id.clone(), SettingsChange::Columns(columns)),
            (
                sheet_id,
                SettingsChange::Protection(Some(Box::new(protection))),
            ),
        ],
        ..DocumentChanges::default()
    }
}

fn refused_with(workbook: &mut Workbook, cell: &str) -> Option<ProblemCode> {
    let edit = format!(r#"[{{"action":"writeCells","target":"Data!{cell}","values":5}}]"#);
    let result = workbook.edit(edits_from_json(&edit).unwrap(), &EditOptions::default());
    result.problems.first().map(|problem| problem.code)
}

/// An input form: most of its open cells are blank.
#[test]
fn a_file_brings_its_locks_along() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    let style: Style = from_json(UNLOCKED).unwrap();
    let unlocked = store.add_style(style);
    store.set_number(sheet, 0, 0, 1.0, 0);
    store.set_number(sheet, 0, 1, 1.0, unlocked);
    store.clear_cell(sheet, 1, 0, unlocked);

    let opening = OpeningWorkbook::new(store).with_document(protected("s1"));
    let mut workbook = opening.unwrap().finish(Opening::new(1));

    for (cell, is_open) in [
        ("A1", false),
        ("B1", true),
        ("A2", true),
        // Blank and without a format of their own.
        ("B2", false),
        ("C2", true),
        // Past the cells that the file has.
        ("A20", false),
        ("C20", true),
    ] {
        let expected = (!is_open).then_some(ProblemCode::ProtectedSheet);
        assert_eq!(refused_with(&mut workbook, cell), expected, "{cell}");
    }
    let undone = workbook.undo(&sheetwrite_document::UndoOptions::default());
    assert!(undone.problems.is_empty(), "{undone:?}");
}

#[test]
fn a_document_that_does_not_fit_gives_no_workbook() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");

    let refused = OpeningWorkbook::new(store).with_document(protected("s2"));

    let missing = DocumentRefusal::NoSuchSheet(SheetId::new("s2").unwrap());
    assert_eq!(refused.unwrap_err(), missing);
}
