//! The cells a grid shows, packed for drawing, and conditional formats.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// A bulk window of resolved cells, row-major over `n_rows x n_cols`.
#[wasm_bindgen]
#[derive(Debug)]
pub struct WindowView(pub(crate) sheetwrite_engine::WindowView);

#[wasm_bindgen]
impl CellStore {
    /// Replace a sheet's conditional-format rules. Packed columnar encoding,
    /// one entry per rule: `kinds` 0 gt / 1 lt / 2 eqNum / 3 eqStr / 4 eqEmpty /
    /// 5 contains / 6 boolean formula / 7 top or bottom / 8 above or below
    /// average / 9 duplicate or unique / 10 colour scale, data bar or icon
    /// set; `bounds` = normalized `[r0, c0, r1, c1]` per rule; `nums` carries
    /// the numeric operand (the rank of a top rule, the standard deviations
    /// of an average rule); `strs` the text/formula operand; `flags` bit 0 =
    /// match-case for `contains`, bit 1 = stop-if-true, bit 2 = percent,
    /// bit 3 = bottom or below, bit 4 = or equal, bit 5 = unique.
    /// `thresholds` holds, for each kind-10 rule in order, its threshold
    /// count and then a kind and a value per threshold (see the
    /// `THRESHOLD_*` kinds); `threshold_formulas` has one source per
    /// threshold, empty where the value is a number. `areas` holds, for
    /// every rule in order, its area count and then `[r0, c0, r1, c1]` per
    /// area: 0 for a rule over its `bounds` alone; for a rule over several
    /// areas (Excel's `sqref`), `bounds` is their bounding box and the first
    /// area's top-left is the cell its formulas are written for.
    ///
    /// Formula strings are parsed once here, never once per visible cell.
    /// Rules of unknown kind are left out. A formula over
    /// `MAX_CONDITIONAL_FORMULA_BYTES`, or one with a syntax error, reads as
    /// `#REF!`, so its rule is never true.
    #[wasm_bindgen(js_name = setConditionalRules)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rules as flat typed arrays, without building an object per rule"
    )]
    pub fn set_conditional_rules(
        &mut self,
        sheet: u32,
        kinds: &[u8],
        bounds: &[u32],
        nums: &[f64],
        strs: Vec<String>,
        flags: &[u8],
        thresholds: &[f64],
        threshold_formulas: Vec<String>,
        areas: &[u32],
    ) {
        self.0.store_for_old_calls().set_conditional_rules(
            sheet,
            kinds,
            bounds,
            nums,
            strs,
            flags,
            thresholds,
            threshold_formulas,
            areas,
        )
    }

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

/// TRIAL for move 10, never merged.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct ViewMemory(sheetwrite_engine::ViewMemory);

#[wasm_bindgen]
impl ViewMemory {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = setFormats)]
    pub fn set_formats(
        &mut self,
        locales: Vec<String>,
        tags: Vec<String>,
        codes: Vec<String>,
        style_codes: Vec<u32>,
        column_codes: Vec<u32>,
        column_tags: Vec<u32>,
    ) -> bool {
        self.0.set_formats(
            &locales,
            &tags,
            codes,
            [style_codes, column_codes, column_tags],
        )
    }
}

#[wasm_bindgen]
impl CellStore {
    #[wasm_bindgen(js_name = viewTrial)]
    pub fn view_trial(&self, sheet: u32, parts: &[u32], memory: &mut ViewMemory) -> Vec<u8> {
        self.0.view_trial(sheet, parts, &mut memory.0)
    }
}
