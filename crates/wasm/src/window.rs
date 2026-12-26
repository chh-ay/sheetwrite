//! The cells a grid shows, packed for drawing.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// A bulk window of resolved cells, row-major over `n_rows x n_cols`.
#[wasm_bindgen]
#[derive(Debug)]
pub struct WindowView(pub(crate) sheetwrite_engine::WindowView);

#[wasm_bindgen]
impl CellStore {
    /// One bulk read of a rectangular window for the renderer. Returns
    /// contiguous packed cell data (row-major over `rows x columns`) with pool IDs
    /// and window-local formula-error strings, avoiding per-cell boundary reads.
    #[wasm_bindgen(js_name = getWindow)]
    pub fn get_window(
        &self,
        sheet: u32,
        row_start: usize,
        row_end: usize,
        columns: &[u32],
    ) -> WindowView {
        WindowView(self.0.get_window(sheet, row_start, row_end, columns))
    }

    /// Bulk read of an explicit row list (sorted/filtered views) — same output
    /// shape as `get_window`, rows taken from `rows` rather than a range.
    #[wasm_bindgen(js_name = getWindowRows)]
    pub fn get_window_rows(&self, sheet: u32, rows: &[u32], columns: &[u32]) -> WindowView {
        WindowView(self.0.get_window_rows(sheet, rows, columns))
    }
}

#[wasm_bindgen]
impl WindowView {
    /// The string pool epoch the window was read in. Its string ids are
    /// valid only within that epoch (see `CellStore::string_pool_epoch`).
    #[wasm_bindgen(js_name = stringPoolEpoch)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn string_pool_epoch(&self) -> u32 {
        self.0.string_pool_epoch()
    }

    /// Rows in the window.
    ///
    /// @enginePublic Result dimensions let engine hosts interpret a window without core.
    #[wasm_bindgen(getter, js_name = nRows)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn n_rows(&self) -> u32 {
        self.0.n_rows()
    }

    /// Columns in the window.
    ///
    /// @enginePublic Result dimensions let engine hosts interpret a window without core.
    #[wasm_bindgen(getter, js_name = nCols)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn n_cols(&self) -> u32 {
        self.0.n_cols()
    }

    /// Consume the complete fixed-width window payload. The returned
    /// `Uint8Array` is copied by wasm-bindgen into JS-owned memory.
    #[wasm_bindgen(js_name = takePacked)]
    pub fn take_packed(&mut self) -> Vec<u8> {
        self.0.take_packed()
    }

    /// Consume formula-error sentinel strings referenced by the packed data.
    #[wasm_bindgen(js_name = takeStrings)]
    pub fn take_strings(&mut self) -> Vec<String> {
        self.0.take_strings()
    }

    /// Consume the thresholds the window resolved for its colour scales,
    /// data bars and icon sets: each one's threshold values in the order of
    /// the rules that reach the window, NaN where the range has no number.
    #[wasm_bindgen(js_name = takeConditionalValues)]
    pub fn take_conditional_values(&mut self) -> Vec<f64> {
        self.0.take_conditional_values()
    }
}
