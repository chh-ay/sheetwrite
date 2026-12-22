//! XLSX files read into the store and written from it.

use super::*;
use sheetwrite_xlsx::styles::{CellFormat, StylesPart};
use sheetwrite_xlsx::{
    Cell, CellAddress, DefinedName, ExternalBook, ExternalCell, ExternalSheet, ExternalValue,
    Formula, FormulaKind, Limits, Row, SheetEvent, SheetInfo, SheetSink, Value, Visibility,
    WorkbookReader, WorkbookWriter, WriteOptions,
};

/// A one-sheet file whose rows hold the numbers of `rows`, with no `<dimension>`.
fn file_of_numbers(rows: &[&[f64]]) -> Vec<u8> {
    let mut writer = WorkbookWriter::new(Vec::new(), &WriteOptions::DEFAULT);
    let info = SheetInfo {
        name: "Data".to_owned(),
        visibility: Visibility::Visible,
    };
    let mut sheet = writer.sheet(info).unwrap();
    for (row, values) in (0_u32..).zip(rows) {
        for (column, &number) in (0_u32..).zip(values.iter()) {
            let cell = Cell {
                address: CellAddress { row, column },
                style: None,
                value: Value::Number(number),
                formula: None,
                cell_metadata: 0,
                value_metadata: 0,
            };
            sheet.event(&SheetEvent::Cell(cell)).unwrap();
        }
    }
    sheet.finish().unwrap();
    writer.finish().unwrap()
}

/// A formula cell whose file saved `value` for it; `always` is Excel's mark
/// of a formula it calculates always.
const fn formula_cell(address: CellAddress, text: &str, value: f64, always: bool) -> Cell<'_> {
    Cell {
        address,
        style: None,
        value: Value::Number(value),
        formula: Some(Formula {
            text,
            kind: FormulaKind::Normal,
            range: None,
            always,
        }),
        cell_metadata: 0,
        value_metadata: 0,
    }
}

/// A file whose one sheet holds the formulas `formulas` in column A, as a
/// file spells them, and which links to `Budget 2024.xlsx`, whose sheet
/// `Annual` saved 1,200 in C10 and 300 in C11.
fn file_with_link(formulas: &[&str]) -> Vec<u8> {
    let mut writer = WorkbookWriter::new(Vec::new(), &WriteOptions::DEFAULT);
    let info = SheetInfo {
        name: "Report".to_owned(),
        visibility: Visibility::Visible,
    };
    let mut sheet = writer.sheet(info).unwrap();
    for (row, &text) in (0_u32..).zip(formulas) {
        let cell = Cell {
            address: CellAddress { row, column: 0 },
            style: None,
            value: Value::Blank,
            formula: Some(Formula {
                always: false,
                text,
                kind: FormulaKind::Normal,
                range: None,
            }),
            cell_metadata: 0,
            value_metadata: 0,
        };
        sheet.event(&SheetEvent::Cell(cell)).unwrap();
    }
    sheet.finish().unwrap();
    let saved = |row, number| ExternalCell {
        address: CellAddress { row, column: 2 },
        value: ExternalValue::Number(number),
    };
    let book = ExternalBook {
        target: "file:///C:/Reports/Budget%202024.xlsx".to_owned(),
        sheets: vec![ExternalSheet {
            name: "Annual".to_owned(),
            cells: vec![saved(9, 1200.0), saved(10, 300.0)],
        }],
    };
    writer.external_link(&book).unwrap();
    writer.finish().unwrap()
}

/// A formula that reads a linked workbook shows the value the file saved
/// for it, names the book by its file name, and is written back with the
/// link, so it reads the same again.
#[test]
fn a_linked_workbook_reads_its_saved_values_and_writes_back() {
    let file = file_with_link(&["[1]Annual!C10", "SUM('[1]Annual'!C10:C11)", "\"[1]\"&A1"]);
    let mut store = CellStore::new();
    let sheets = store.import_xlsx_file(&file).ok().unwrap();
    let check = |store: &CellStore, sheet: u32| {
        assert_eq!(
            formula_text(store, sheet, 0, 0),
            "=[Budget 2024.xlsx]Annual!C10"
        );
        assert_eq!(number(store, sheet, 0, 0), 1200.0);
        assert_eq!(
            formula_text(store, sheet, 1, 0),
            "=SUM('[Budget 2024.xlsx]Annual'!C10:C11)"
        );
        assert_eq!(number(store, sheet, 1, 0), 1500.0);
        assert_eq!(formula_text(store, sheet, 2, 0), "=\"[1]\"&A1");
    };
    check(&store, sheets.sheet_handles()[0]);

    let written = store.export_xlsx_file(&sheets, 4).ok().unwrap();
    let mut again = CellStore::new();
    let read = again.import_xlsx_file(&written).ok().unwrap();
    check(&again, read.sheet_handles()[0]);
}

/// A circular formula shows the value the file saved for it, as in Excel,
/// and the export saves it again with Excel's mark.
#[test]
fn a_circular_formula_keeps_its_saved_value_through_a_file() {
    let mut writer = WorkbookWriter::new(Vec::new(), &WriteOptions::DEFAULT);
    let info = SheetInfo {
        name: "Loop".to_owned(),
        visibility: Visibility::Visible,
    };
    let mut sheet = writer.sheet(info).unwrap();
    let at = |column| CellAddress { row: 0, column };
    for cell in [
        formula_cell(at(0), "B1", 3.0, true),
        formula_cell(at(1), "A1+1", 3.0, true),
        formula_cell(at(2), "2*3", 5.0, false),
    ] {
        sheet.event(&SheetEvent::Cell(cell)).unwrap();
    }
    sheet.finish().unwrap();
    let mut file = writer.finish().unwrap();
    for _ in 0..2 {
        let mut store = CellStore::new();
        let sheets = store.import_xlsx_file(&file).ok().unwrap();
        let shown = [0, 1, 2].map(|column| number(&store, sheets.sheet_handles()[0], 0, column));
        assert_eq!(shown, [3.0, 3.0, 6.0]);
        file = store.export_xlsx_file(&sheets, 4).ok().unwrap();
    }
}

/// A file whose sheet `Data` holds 1, 2 and 3 in column A, the second in a
/// hidden row, a formatted empty cell in B1, and formulas in column C that
/// read the hidden row and the names `Total` and `Twice`.
fn file_with_names_and_styles() -> Vec<u8> {
    let mut writer = WorkbookWriter::new(Vec::new(), &WriteOptions::DEFAULT);
    let info = SheetInfo {
        name: "Data".to_owned(),
        visibility: Visibility::Visible,
    };
    let mut sheet = writer.sheet(info).unwrap();
    let formulas = ["SUBTOTAL(109,A1:A3)", "SUM(Total)", "Twice(A3)"];
    for (row, formula) in (0_u32..).zip(formulas) {
        let hidden = Row {
            hidden: row == 1,
            ..Row::plain(row)
        };
        sheet.event(&SheetEvent::Row(hidden)).unwrap();
        let at = |column| CellAddress { row, column };
        let blank = Cell {
            address: at(1),
            style: Some(1),
            value: Value::Blank,
            formula: None,
            cell_metadata: 0,
            value_metadata: 0,
        };
        let number = Cell {
            address: at(0),
            style: None,
            value: Value::Number(f64::from(row + 1)),
            ..blank
        };
        sheet.event(&SheetEvent::Cell(number)).unwrap();
        if row == 0 {
            sheet.event(&SheetEvent::Cell(blank)).unwrap();
        }
        let computed = formula_cell(at(2), formula, 0.0, false);
        sheet.event(&SheetEvent::Cell(computed)).unwrap();
    }
    sheet.finish().unwrap();
    let mut styles = StylesPart::default();
    let percent = CellFormat {
        number_format: Some(9),
        ..CellFormat::default()
    };
    styles.sheet.cell_formats = vec![CellFormat::default(), percent];
    writer.styles(&styles).unwrap();
    let defined = |name: &str, formula: &str| DefinedName {
        name: Some(name.to_owned()),
        comment: Some("kept".to_owned()),
        formula: formula.to_owned(),
        ..DefinedName::default()
    };
    writer.defined_name(defined("Total", "Data!$A$1:$A$3"));
    writer.defined_name(defined("Twice", "_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)"));
    writer.finish().unwrap()
}

/// Formulas read the names and hidden rows of a file, and an export writes
/// both again with the cells' formats; a name follows its sheet's new name.
#[test]
fn names_hidden_rows_and_formats_survive_a_file() {
    let mut file = file_with_names_and_styles();
    for name in ["Data", "Facts"] {
        let mut store = CellStore::new();
        let workbook = store.import_xlsx_file(&file).ok().unwrap();
        let sheet = workbook.sheet_handles()[0];
        let shown = [0, 1, 2].map(|row| number(&store, sheet, row, 2));
        assert_eq!(shown, [4.0, 6.0, 6.0]);
        assert_eq!(store.cell_style_id(sheet, 0, 1), 1);
        assert!(store.rename_sheet(sheet, name, "Facts"));
        file = store.export_xlsx_file(&workbook, 4).ok().unwrap();
    }
    let reader = WorkbookReader::open(file.as_slice(), Limits::DEFAULT).unwrap();
    let names: Vec<_> = reader.workbook().defined_names.iter().collect();
    let formulas: Vec<_> = names.iter().map(|name| name.formula.as_str()).collect();
    assert_eq!(
        formulas,
        ["Facts!$A$1:$A$3", "_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)"]
    );
    assert!(names
        .iter()
        .all(|name| name.comment.as_deref() == Some("kept")));
}

/// Numbers that are not whole are written with the engine's own digits,
/// with an exponent outside `[1e-7, 1e21)`, and read back to the same double.
#[test]
fn numbers_read_back_as_written() {
    let numbers = [
        0.1,
        -2.5,
        1.0 / 3.0,
        123_456.789,
        -1.5e-8,
        2.2250738585072014e-308,
        5e-324,
        1.2345e25,
        -f64::MAX,
    ];
    let mut store = CellStore::new();
    let sheets = store
        .import_xlsx_file(&file_of_numbers(&[&numbers]))
        .ok()
        .unwrap();
    let written = store.export_xlsx_file(&sheets, 4).ok().unwrap();
    let mut again = CellStore::new();
    let read = again.import_xlsx_file(&written).ok().unwrap();
    for (column, &expected) in numbers.iter().enumerate() {
        assert_eq!(
            number(&again, read.sheet_handles()[0], 0, column).to_bits(),
            expected.to_bits()
        );
    }
}

#[test]
fn a_row_wider_than_the_sheet_keeps_every_cell() {
    let wide: Vec<f64> = (0..40).map(f64::from).collect();
    let file = file_of_numbers(&[&[1.0], &wide, &[2.0]]);
    let mut store = CellStore::new();
    let sheets = store.import_xlsx_file(&file).ok().unwrap();
    assert_eq!(number(&store, sheets.sheet_handles()[0], 0, 0), 1.0);
    for (column, &expected) in wide.iter().enumerate() {
        assert_eq!(
            number(&store, sheets.sheet_handles()[0], 1, column),
            expected
        );
    }
    assert_eq!(number(&store, sheets.sheet_handles()[0], 2, 0), 2.0);
}

#[test]
fn a_written_file_reads_back_with_its_formulas_and_spills() {
    let mut store = CellStore::new();
    let sheets = store
        .import_xlsx_file(&file_of_numbers(&[&[2.0, 3.0]]))
        .ok()
        .unwrap();
    let sheet = sheets.sheet_handles()[0];
    store.set_formula(sheet, 0, 2, "=A1*B1", 0);
    store.set_formula(sheet, 1, 0, "=SEQUENCE(3)", 0);
    let file = store.export_xlsx_file(&sheets, 4).ok().unwrap();

    let mut again = CellStore::new();
    let read = again.import_xlsx_file(&file).ok().unwrap();
    assert_eq!(
        formula_text(&again, read.sheet_handles()[0], 0, 2),
        "=A1*B1"
    );
    assert_eq!(number(&again, read.sheet_handles()[0], 0, 2), 6.0);
    assert_eq!(
        formula_text(&again, read.sheet_handles()[0], 1, 0),
        "=SEQUENCE(3)"
    );
    let spilled: Vec<f64> = (1..4)
        .map(|row| number(&again, read.sheet_handles()[0], row, 0))
        .collect();
    assert_eq!(spilled, [1.0, 2.0, 3.0]);
}
