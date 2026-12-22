//! Excel workbooks into the sheets of a store.

use std::io::Cursor;

use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_engine::files::xlsx::{ImportError, ImportOptions, LoadProblem, LoadedWorkbook};
use sheetwrite_xlsx::Limits;
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::javascript_error;

fn failure(error: ImportError) -> JsError {
    javascript_error(match error {
        ImportError::File(fault) => format!("file {fault}"),
        ImportError::Sheet(name, refusal) => format!("sheet {refusal:?} {name}"),
        ImportError::Store(reason) => format!("store {reason}"),
    })
}

/// A workbook that was read and isn't in a store yet. It holds the cells itself, so `free` leaves
/// no trace.
#[wasm_bindgen]
#[derive(Debug)]
pub struct XlsxImport {
    workbook: LoadedWorkbook,
}

#[wasm_bindgen]
impl XlsxImport {
    /// Reads the bytes of an `.xlsx` file. `cells_max` is rows times columns of one sheet.
    #[wasm_bindgen(constructor)]
    pub fn new(file: Vec<u8>, cells_max: usize) -> Result<Self, JsError> {
        let options = ImportOptions {
            cells_max,
            limits: Limits::default(),
        };
        let workbook = LoadedWorkbook::read(Cursor::new(file), &options).map_err(failure)?;
        Ok(Self { workbook })
    }

    #[wasm_bindgen(js_name = sheetNames)]
    #[must_use]
    pub fn sheet_names(&self) -> Vec<String> {
        self.workbook.sheet_names().map(str::to_owned).collect()
    }

    /// Rows, then columns of each sheet.
    #[wasm_bindgen(js_name = sheetSizes)]
    #[must_use]
    pub fn sheet_sizes(&self) -> Vec<u32> {
        let sizes = self.workbook.sheet_sizes();
        sizes
            .flat_map(|(rows, columns)| [rows, columns].map(u32_from_usize))
            .collect()
    }

    /// How many styles `fill` takes.
    #[wasm_bindgen(js_name = formatCount)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn format_count(&self) -> u32 {
        self.workbook.format_count()
    }

    /// Gives the cells to `sheets` of `store`, which hold nothing yet. `styles` has the store's
    /// style of each cell format of the file. Returns what the store couldn't take.
    #[wasm_bindgen(js_name = fill)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a WebAssembly export: the copies of the arrays are Rust's"
    )]
    pub fn fill(
        self,
        store: &mut CellStore,
        sheets: Vec<u32>,
        styles: Vec<u32>,
    ) -> Result<Vec<String>, JsError> {
        let filled = self.workbook.fill(&mut store.0, &sheets, &styles);
        let spelled = |problem: LoadProblem| format!("{problem:?}");
        Ok(filled.map_err(failure)?.into_iter().map(spelled).collect())
    }
}
