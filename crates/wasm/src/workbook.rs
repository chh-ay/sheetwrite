//! The workbook as a whole: making it, saving its state, and the memory it uses.

use js_sys::Uint8Array;
use sheetwrite_document::{
    blocks_from_bytes, edits_with_blocks, options_from_json, Edit, EditOptions, EditResult,
    Problems,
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
    ///
    /// `places` is a JSON list of a grid's places, each a list of addresses. If the edit has
    /// moved anything, the answer has them as `places`, where they are now, or `placesError` if
    /// they can't be read.
    #[wasm_bindgen(js_name = edit)]
    pub fn edit(
        &mut self,
        edits: &str,
        options: &str,
        blocks: Vec<Uint8Array>,
        places: Option<String>,
    ) -> String {
        let workbook = self.0.for_change();
        let read = read_call(edits, options, &blocks);
        let made = read.map(|(list, chosen)| workbook.edit(list, &chosen));
        answer(made, workbook, places.as_deref())
    }

    /// Says what `edit` would do, and changes nothing.
    #[wasm_bindgen(js_name = check)]
    pub fn check(&mut self, edits: &str, options: &str, blocks: Vec<Uint8Array>) -> String {
        let workbook = self.0.for_change();
        let read = read_call(edits, options, &blocks);
        let checked = read.map(|(list, chosen)| workbook.check(list, &chosen));
        answer(checked, workbook, None)
    }

    /// The version of the workbook, as an `EditResult` has it. It reads no formula.
    /// @internal
    /// @enginePublic The grid that asks for it isn't published yet.
    #[wasm_bindgen(js_name = version)]
    pub fn version(&self) -> String {
        self.0.workbook().version().to_string()
    }

    /// Takes back the person's last edit, as `Workbook::undo` does. `options` and the answer
    /// are JSON, and `places` is as for `edit`.
    #[wasm_bindgen(js_name = undo)]
    pub fn undo(&mut self, options: &str, places: Option<String>) -> String {
        let workbook = self.0.for_change();
        let undone = options_from_json(options).map(|chosen| workbook.undo(&chosen));
        answer(undone, workbook, places.as_deref())
    }

    /// Makes again what `undo` took back last.
    #[wasm_bindgen(js_name = redo)]
    pub fn redo(&mut self, options: &str, places: Option<String>) -> String {
        let workbook = self.0.for_change();
        let made_again = options_from_json(options).map(|chosen| workbook.redo(&chosen));
        answer(made_again, workbook, places.as_deref())
    }

    /// Reads at most `count` of the formulas that wait since the workbook was opened, and says
    /// whether all are read: `{"isFinished":true,"problems":[…]}`. The last call calculates, and
    /// names the formulas that can't be read here.
    ///
    /// An edit, a check and most questions read those that are left by themselves, and the
    /// version stays. So call this until `isFinished`, also when other calls came in between,
    /// and draw again then.
    /// @internal
    /// @enginePublic The workbook that will be opened with its formulas unread isn't published yet.
    #[wasm_bindgen(js_name = readFormulas)]
    pub fn read_formulas(&mut self, count: usize) -> String {
        self.0.for_change().read_formulas(count).to_json()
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
        let workbook = self.0.workbook();
        workbook.memory_state().map_err(javascript_error)
    }

    /// The bytes of `exportMemoryState` in pieces that each take a few
    /// milliseconds, or `undefined` after the last. They fit together only
    /// when nothing changes the store in between.
    #[wasm_bindgen(js_name = exportMemoryPiece)]
    pub fn export_memory_piece(&self, position: usize) -> Result<Option<Vec<u8>>, JsError> {
        let workbook = self.0.workbook();
        workbook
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

fn answer(done: Result<EditResult, Problems>, workbook: &Workbook, places: Option<&str>) -> String {
    let result = done.unwrap_or_else(|problems| EditResult::refused(problems, workbook.version()));
    workbook.result_to_json(&result, places)
}
