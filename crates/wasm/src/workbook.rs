//! The workbook as a whole: making it, saving its state, and the memory it uses.

use js_sys::Uint8Array;
use sheetwrite_document::{
    blocks_from_bytes, edits_with_blocks, options_from_json, Edit, EditOptions, EditResult,
    KeptText, Permissions, Problems,
};
use sheetwrite_engine::Workbook;
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::{chosen_clock, javascript_error, random_seed, JavaScriptBytes};

#[wasm_bindgen]
impl CellStore {
    /// An empty workbook with no sheets.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<Self, JsError> {
        let clock = chosen_clock()?;

        Self::of(sheetwrite_engine::CellStore::for_host(clock, random_seed()))
    }

    /// Makes all the edits of a JSON list, or none of them when one is refused. `options`
    /// is an object, and the answer is an `EditResult`, both as JSON. An edit names cells of
    /// `blocks`, which `packCellBlock` makes, by their place there. A list that can't be
    /// read is refused, too, with its problems.
    #[wasm_bindgen(js_name = edit)]
    pub fn edit(&mut self, edits: &str, options: &str, blocks: Vec<Uint8Array>) -> String {
        let workbook = self.0.for_change();
        let read = read_call(edits, options, &blocks);
        let made = read.map(|(list, chosen)| workbook.edit(list, &chosen));
        answer(made, workbook)
    }

    /// Says what `edit` would do, and changes nothing.
    #[wasm_bindgen(js_name = check)]
    pub fn check(&mut self, edits: &str, options: &str, blocks: Vec<Uint8Array>) -> String {
        let workbook = self.0.for_change();
        let read = read_call(edits, options, &blocks);
        let checked = read.map(|(list, chosen)| workbook.check(list, &chosen));
        answer(checked, workbook)
    }

    /// Takes back the person's last edit, as `Workbook::undo` does. `options` and the answer
    /// are JSON.
    #[wasm_bindgen(js_name = undo)]
    pub fn undo(&mut self, options: &str) -> String {
        let workbook = self.0.for_change();
        let undone = options_from_json(options).map(|chosen| workbook.undo(&chosen));
        answer(undone, workbook)
    }

    /// Makes again what `undo` took back last.
    #[wasm_bindgen(js_name = redo)]
    pub fn redo(&mut self, options: &str) -> String {
        let workbook = self.0.for_change();
        let made_again = options_from_json(options).map(|chosen| workbook.redo(&chosen));
        answer(made_again, workbook)
    }

    /// What the person may do from now on, in place of what was set before. `edit`, `check`,
    /// `undo` and `redo` ask it. Don't give these to an edit as its options: those are the
    /// app's, and the person can't undo such an edit.
    #[wasm_bindgen(js_name = setPermissions)]
    pub fn set_permissions(&mut self, permissions: Vec<String>) -> Result<(), JsError> {
        let texts = permissions.iter().map(|text| KeptText::new(text));
        let list = texts.collect::<Option<_>>().and_then(Permissions::new);
        let chosen = list.ok_or_else(|| {
            JsError::new("Sheetwrite: setPermissions takes up to 1,000 texts, none of them empty")
        })?;
        self.0.for_change().set_permissions(chosen);
        Ok(())
    }

    /// Import into a fresh instance; failure never mutates the source store.
    #[wasm_bindgen(js_name = importMemoryState)]
    pub fn import_memory_state(bytes: Uint8Array) -> Result<Self, JsError> {
        let source = JavaScriptBytes(bytes);

        let store = sheetwrite_engine::CellStore::read_memory_state(chosen_clock()?, &source)
            .map_err(javascript_error)?;
        Self::of(store)
    }

    /// Benchmark diagnostic: `[current matrix bytes, peak matrix bytes, allocations]`.
    #[wasm_bindgen(js_name = formulaMatrixResourceStats)]
    pub fn formula_matrix_resource_stats(&self) -> Vec<f64> {
        self.0.formula_matrix_resource_stats()
    }

    /// Zeroes the counters that `formulaMatrixResourceStats` reports.
    #[wasm_bindgen(js_name = resetFormulaMatrixResourceStats)]
    pub fn reset_formula_matrix_resource_stats(&self) {
        self.0.reset_formula_matrix_resource_stats()
    }

    /// Reclaim unreachable text and release growth slack at a transaction barrier.
    /// Raw pool IDs must be discarded when `stringPoolEpoch` changes.
    #[wasm_bindgen(js_name = compactStringStorage)]
    pub fn compact_string_storage(&mut self) {
        self.0.store_for_old_calls().compact_string_storage()
    }

    /// Raw string IDs are valid only within this epoch, including window IDs.
    #[wasm_bindgen(js_name = stringPoolEpoch)]
    pub fn string_pool_epoch(&self) -> u32 {
        self.0.string_pool_epoch()
    }

    /// Export only live state, not allocator slack or a dependency-index cache.
    #[wasm_bindgen(js_name = exportMemoryState)]
    pub fn export_memory_state(&self) -> Result<Vec<u8>, JsError> {
        self.0.memory_state().map_err(javascript_error)
    }

    /// The bytes of `exportMemoryState` in pieces that each take a few
    /// milliseconds, or `undefined` after the last. They fit together only
    /// when nothing changes the store in between.
    #[wasm_bindgen(js_name = exportMemoryPiece)]
    pub fn export_memory_piece(&self, position: usize) -> Result<Option<Vec<u8>>, JsError> {
        self.0
            .memory_state_piece(position)
            .map_err(javascript_error)
    }
}

fn read_call(
    edits: &str,
    options: &str,
    blocks: &[Uint8Array],
) -> Result<(Vec<Edit>, EditOptions), Problems> {
    let received = blocks_from_bytes(blocks.iter().map(Uint8Array::to_vec))?;
    Ok((
        edits_with_blocks(edits, received)?,
        options_from_json(options)?,
    ))
}

fn answer(done: Result<EditResult, Problems>, workbook: &Workbook) -> String {
    done.unwrap_or_else(|problems| EditResult::refused(problems, workbook.version()))
        .to_json()
}
