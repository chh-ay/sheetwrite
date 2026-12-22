//! The workbook as a whole: making it, saving its state, and the memory it uses.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::{chosen_clock, javascript_error, random_seed, JavaScriptBytes};

#[wasm_bindgen]
impl CellStore {
    /// An empty workbook with no sheets.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<Self, JsError> {
        let clock = chosen_clock()?;

        Ok(Self::of(sheetwrite_engine::CellStore::for_host(
            clock,
            random_seed(),
        )))
    }

    /// Import into a fresh instance; failure never mutates the source store.
    #[wasm_bindgen(js_name = importMemoryState)]
    pub fn import_memory_state(bytes: js_sys::Uint8Array) -> Result<Self, JsError> {
        let source = JavaScriptBytes(bytes);

        sheetwrite_engine::CellStore::read_memory_state(chosen_clock()?, &source)
            .map(Self::of)
            .map_err(javascript_error)
    }

    /// Sets the workbook-wide limits on dense cells and on local-page cells,
    /// each capped at the engine's ceiling (5,000,000 and 20,000,000). A sheet
    /// added or grown past the dense limit continues in local pages, and one
    /// that would pass the local limit is refused. Sheets already held stay
    /// where they are, so a host sets the limits before adding sheets.
    #[wasm_bindgen(js_name = setStorageLimits)]
    pub fn set_storage_limits(&mut self, dense_cells: usize, local_paged_cells: usize) {
        self.0.set_storage_limits(dense_cells, local_paged_cells)
    }

    /// Bytes held by each part of the store, in the flat layout that
    /// `packages/core/src/resource-accounting.ts` reads: `[schema, owner count,
    /// hash estimate version, (logical, allocated, entries) per owner, totals]`.
    #[wasm_bindgen(js_name = memoryStats)]
    pub fn memory_stats(&self) -> Vec<f64> {
        self.0.memory_stats()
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
        self.0.compact_string_storage()
    }

    /// Raw string IDs are valid only within this epoch, including window IDs.
    #[wasm_bindgen(js_name = stringPoolEpoch)]
    pub fn string_pool_epoch(&self) -> u32 {
        self.0.string_pool_epoch()
    }

    /// Bytes of WebAssembly memory committed so far; 0 in a native build.
    #[wasm_bindgen(js_name = wasmCommittedBytes)]
    pub fn wasm_committed_bytes(&self) -> usize {
        core::arch::wasm32::memory_size::<0>().saturating_mul(65_536)
    }

    /// Export only live state, not allocator slack or a dependency-index cache.
    #[wasm_bindgen(js_name = exportMemoryState)]
    pub fn export_memory_state(&self) -> Result<Vec<u8>, JsError> {
        self.0.memory_state().map_err(javascript_error)
    }
}
