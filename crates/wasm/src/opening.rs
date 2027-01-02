//! Opening a workbook, a small part in each call, so that the page can show something between
//! them.

use std::io::Cursor;

use sheetwrite_document::file_kind_to_json;
use sheetwrite_engine::files::document::{file_kind as kind_of, Limits};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::{chosen_clock, new_opening, random_seed};

/// What a file is, by the names of its entries: `{"kind":"sheetwrite"}`, `{"kind":"xlsx"}` or
/// `{"kind":"unknown"}`, such as for CSV. `{"problem":{…}}` for one that is damaged.
/// @internal
/// @enginePublic The workbook that will open files with it isn't published yet.
#[wasm_bindgen(js_name = fileKind)]
#[must_use]
pub fn file_kind(file: &[u8]) -> String {
    file_kind_to_json(&kind_of(Cursor::new(file), &Limits::default()))
}

/// A workbook on its way in. Call `advance` until its answer isn't "unfinished" any more, then
/// `take` the workbook. Nothing of it is there before, and freeing this leaves nothing behind.
/// @internal
/// @enginePublic The workbook that will be opened with it isn't published yet.
#[wasm_bindgen]
#[derive(Debug)]
pub struct OpeningWorkbook(sheetwrite_engine::OpeningWorkbook);

#[wasm_bindgen]
impl OpeningWorkbook {
    /// For cells that `addCells` brings. `head` is the document without them, as JSON: its
    /// sheets with the first cell of each block, its styles, settings and objects.
    #[wasm_bindgen(constructor)]
    pub fn new(head: &str) -> Result<Self, JsError> {
        let store = empty_store()?;
        let opening = new_opening()?;
        Ok(Self(sheetwrite_engine::OpeningWorkbook::of_pieces(
            store, head, opening,
        )))
    }

    /// For the bytes of a file of our own.
    /// @enginePublic The workbook that will be opened with it isn't published yet.
    #[wasm_bindgen(js_name = ofFile)]
    pub fn of_file(file: Vec<u8>) -> Result<Self, JsError> {
        let store = empty_store()?;
        let opening = new_opening()?;
        Ok(Self(sheetwrite_engine::OpeningWorkbook::of_file(
            store, file, opening,
        )))
    }

    /// Takes one block that `packCellBlock` has made, in any order. `first` is its first cell,
    /// such as `A2`. What is wrong with it is in the next answer of `advance`.
    /// @enginePublic The workbook that will be opened with it isn't published yet.
    #[wasm_bindgen(js_name = addCells)]
    pub fn add_cells(&mut self, sheet_id: &str, first: &str, block: &[u8]) {
        self.0.add_cells(sheet_id, first, block);
    }

    /// Takes one of the lists that the head counts as `objectPieces`, as JSON.
    /// @enginePublic The workbook that will be opened with it isn't published yet.
    #[wasm_bindgen(js_name = addObjects)]
    pub fn add_objects(&mut self, objects: &str) {
        self.0.add_objects(objects);
    }

    /// Does the next part of the work. The answer is an `OpenResult` as JSON, with the status
    /// "unfinished", "opened" or "refused". The code `code-not-loaded` means that the loader fetches
    /// the code for some of the objects: open the same bytes again once it is there.
    /// @enginePublic The workbook that will be opened with it isn't published yet.
    #[wasm_bindgen(js_name = advance)]
    pub fn advance(&mut self) -> String {
        self.0.advance().to_json()
    }

    /// The opened workbook, once; `undefined` before `advance` says "opened".
    /// @enginePublic The workbook that will be opened with it isn't published yet.
    #[wasm_bindgen(js_name = take)]
    pub fn take(&mut self) -> Option<CellStore> {
        self.0.take().map(CellStore::of_workbook)
    }
}

fn empty_store() -> Result<sheetwrite_engine::CellStore, JsError> {
    let clock = chosen_clock()?;
    Ok(sheetwrite_engine::CellStore::for_host(clock, random_seed()))
}
