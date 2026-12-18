//! XLSX files read into the store and written from it.

use super::*;
use sheetwrite_xlsx::{
    Cell, CellAddress, SheetEvent, SheetInfo, SheetSink, Value, Visibility, WorkbookWriter,
    WriteOptions,
};

/// A one-sheet file whose rows hold the numbers of `rows`, with no `<dimension>`.
#[expect(
    clippy::unwrap_used,
    reason = "a test fixture: a failed write is a failed test"
)]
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

#[test]
#[expect(clippy::unwrap_used, reason = "a failed import is a failed test")]
fn a_row_wider_than_the_sheet_keeps_every_cell() {
    let wide: Vec<f64> = (0..40).map(f64::from).collect();
    let file = file_of_numbers(&[&[1.0], &wide, &[2.0]]);
    let mut store = CellStore::new();
    let sheets = store.import_xlsx_cells(&file).ok().unwrap();
    assert_eq!(number(&store, sheets[0], 0, 0), 1.0);
    for column in 0..40 {
        assert_eq!(number(&store, sheets[0], 1, column), wide[column]);
    }
    assert_eq!(number(&store, sheets[0], 2, 0), 2.0);
}

#[test]
#[expect(
    clippy::unwrap_used,
    reason = "a failed export or import is a failed test"
)]
fn a_written_file_reads_back_with_its_formulas_and_spills() {
    let mut store = CellStore::new();
    let sheets = store
        .import_xlsx_cells(&file_of_numbers(&[&[2.0, 3.0]]))
        .ok()
        .unwrap();
    let sheet = sheets[0];
    store.set_formula(sheet, 0, 2, "=A1*B1", 0);
    store.set_formula(sheet, 1, 0, "=SEQUENCE(3)", 0);
    let file = store.export_xlsx_cells(&sheets, 4).ok().unwrap();

    let mut again = CellStore::new();
    let read = again.import_xlsx_cells(&file).ok().unwrap();
    assert_eq!(formula_text(&again, read[0], 0, 2), "=A1*B1");
    assert_eq!(number(&again, read[0], 0, 2), 6.0);
    assert_eq!(formula_text(&again, read[0], 1, 0), "=SEQUENCE(3)");
    let spilled: Vec<f64> = (1..4).map(|row| number(&again, read[0], row, 0)).collect();
    assert_eq!(spilled, [1.0, 2.0, 3.0]);
}
