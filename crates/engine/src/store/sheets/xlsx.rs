//! Experimental: XLSX files read into the store and written from it by the
//! `sheetwrite-xlsx` crate, inside the lazily loaded `xlsx` family.
//!
//! The store holds what formulas read: cells, names, hidden rows and linked
//! workbooks. An [`XlsxWorkbook`] holds the rest of the file, from the import
//! to the export.

use super::*;
use crate::convert::{u32_from_usize, usize_from_u32};
use sheetwrite_xlsx::styles::StylesPart;
use sheetwrite_xlsx::worksheet::Worksheet;
use sheetwrite_xlsx::{CellRange, DefinedName, Row, Workbook};

mod export;
mod import;
mod names;

/// An XLSX file's sheets in the store, and everything of the file that the
/// store does not hold. `exportXlsx` writes both.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct XlsxWorkbook {
    workbook: Workbook,
    /// By place in `workbook.defined_names`: the formula the store got for the
    /// name, in editor spelling; `None` for a name it did not take.
    name_sources: Vec<Option<String>>,
    /// In tab order, as `workbook.sheets`.
    sheets: Vec<XlsxSheet>,
    styles: Option<StylesPart>,
    theme: Option<Vec<u8>>,
}

/// One sheet of an [`XlsxWorkbook`].
#[derive(Debug, Default)]
struct XlsxSheet {
    /// The store's handle of the sheet.
    handle: u32,
    worksheet: Worksheet,
    /// The range the file says the sheet uses.
    dimension: Option<CellRange>,
    /// The rows with attributes, top to bottom.
    rows: Vec<Row>,
}

#[wasm_bindgen]
impl XlsxWorkbook {
    /// A new file of `sheets`, in that order, with nothing but what the store holds.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(sheets: &[u32]) -> Self {
        let listed = sheets.iter().map(|&handle| XlsxSheet {
            handle,
            ..XlsxSheet::default()
        });
        Self {
            sheets: listed.collect(),
            ..Self::default()
        }
    }

    /// The store's handles of the file's sheets, in tab order.
    #[wasm_bindgen(js_name = sheetHandles)]
    #[must_use]
    pub fn sheet_handles(&self) -> Vec<u32> {
        self.sheets.iter().map(|sheet| sheet.handle).collect()
    }
}
