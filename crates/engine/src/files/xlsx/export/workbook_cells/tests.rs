use crate::files::xlsx::export_tests::plain_options;
use sheetwrite_xlsx::workbook::NewSheet;
use sheetwrite_xlsx::workbook::NewWorkbook;
use sheetwrite_xlsx::workbook::SheetWriter;

use super::{State, WorkbookCells};
use crate::files::xlsx::export::{HostSpelling, SheetExport};
use crate::store::CellStore;

struct NoHost;

impl HostSpelling for NoHost {
    fn spell(&mut self, _formula: &str) -> Option<String> {
        None
    }
}

/// A1 and A5 have numbers.
fn store_with_two_cells() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 5);
    store.set_number(sheet, 0, 0, 1.0, 0);
    store.set_number(sheet, 4, 0, 2.0, 0);
    (store, sheet)
}

fn open_sheet() -> SheetWriter<Vec<u8>> {
    let workbook = NewWorkbook {
        sheets: vec![NewSheet {
            name: "Data".to_owned(),
            ..NewSheet::default()
        }],
        ..NewWorkbook::default()
    };
    workbook
        .write_to(Vec::new())
        .unwrap()
        .start_sheet()
        .unwrap()
}

#[test]
fn a_cell_that_is_missing_in_the_file_stops_the_export() {
    let (mut store, sheet) = store_with_two_cells();
    let mut cells = WorkbookCells::start(&mut store);
    // Nobody tells the cells of this change.
    store.clear_cell(sheet, 4, 0, 0);

    let mut export = SheetExport::new(sheet, plain_options(&cells, &store, sheet));
    let ended = export
        .rows(&store, &mut open_sheet(), &mut NoHost)
        .write(&mut cells, 10);
    assert_eq!(
        ended.unwrap_err().to_string(),
        "The file would lack cells of a sheet, so it isn't finished (the sheet Data, 1 of 2 cells)."
    );
}

#[test]
fn a_file_whose_cells_did_not_fit_in_memory_ends_with_an_error() {
    let (mut store, sheet) = store_with_two_cells();
    let mut cells = WorkbookCells::start(&mut store);
    let (mut writer, mut export) = (
        open_sheet(),
        SheetExport::new(sheet, plain_options(&cells, &store, sheet)),
    );
    assert_eq!(
        export
            .rows(&store, &mut writer, &mut NoHost)
            .write(&mut cells, 1),
        Ok(true)
    );
    // What `before_change` leaves when memory runs out.
    cells.sheets.clear();
    cells.state = State::Lost;

    cells.before_change(&store);
    let ended = export
        .rows(&store, &mut writer, &mut NoHost)
        .write(&mut cells, 1);
    assert_eq!(
        ended.unwrap_err().to_string(),
        "There is too little memory to finish the file, because the workbook changed meanwhile."
    );
}
