//! What a cell read returns across the boundary: one cell's value and style,
//! one cell's style alone, or a batch of cells with their text stored once.

use wasm_bindgen::prelude::*;

use super::CellStore;
use crate::sheet_handle::SheetHandle;
use crate::types::KIND_EMPTY;

#[wasm_bindgen]
impl CellStore {
    /// The style id of one cell: `0`, the default style, for a cell outside
    /// the sheet or not loaded yet, as `getCell` reports it. A write that
    /// keeps the cell's style reads only this, not the whole cell.
    #[wasm_bindgen(js_name = cellStyleId)]
    #[must_use]
    pub fn cell_style_id(&self, sheet: u32, row: usize, column: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return 0;
        };
        if !data.cells.contains_cell(row, column) || !data.cells.is_loaded(row, column) {
            return 0;
        }
        data.cells.style_at(data.cells.index(row, column))
    }
}

/// Result of a single-cell read.
#[wasm_bindgen]
#[derive(Debug)]
pub struct CellOut {
    pub(super) kind: u8,
    pub(super) num: f64,
    pub(super) string: Option<String>,
    pub(super) style: u32,
}

impl CellOut {
    pub(crate) const fn empty() -> Self {
        Self {
            kind: KIND_EMPTY,
            num: 0.0,
            string: None,
            style: 0,
        }
    }
}

#[wasm_bindgen]
impl CellOut {
    /// The kind of the value (`KIND_*`). Errors and cells still loading are
    /// text, with their sentinel in `string`, except a typed error constant,
    /// whose kind is `KIND_ERROR`, also with its sentinel in `string`.
    #[wasm_bindgen(getter, js_name = kind)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn kind(&self) -> u8 {
        self.kind
    }

    /// The number, for number and boolean cells, and for a formula cell whose
    /// kind is `KIND_FORMULA`.
    #[wasm_bindgen(getter, js_name = num)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn num(&self) -> f64 {
        self.num
    }

    /// The text, for text cells, errors and cells still loading.
    #[wasm_bindgen(getter, js_name = string)]
    #[must_use]
    pub fn string(&self) -> Option<String> {
        self.string.clone()
    }

    /// The cell's style id; 0 for a cell outside the sheet or still loading.
    #[wasm_bindgen(getter, js_name = style)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn style(&self) -> u32 {
        self.style
    }
}

/// Resolved values of a sparse coordinate batch, one entry per requested cell.
///
/// Every list holds one entry per cell, in the requested order. Text is stored
/// once: `text_index` names the cell's entry in `strings`, or `-1` when the cell
/// has no text, exactly like [`CellOut::string`] reports it.
#[wasm_bindgen]
pub struct CellSnapshot {
    pub(super) kinds: Vec<u8>,
    pub(super) numbers: Vec<f64>,
    pub(super) styles: Vec<u32>,
    pub(super) text_index: Vec<i32>,
    pub(super) strings: Vec<String>,
}

/// A summary: the lists hold one entry per requested cell.
impl std::fmt::Debug for CellSnapshot {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CellSnapshot")
            .field("cells", &self.kinds.len())
            .field("strings", &self.strings.len())
            .finish_non_exhaustive()
    }
}

#[wasm_bindgen]
impl CellSnapshot {
    /// The kind of each cell's value (`KIND_*`), as [`CellOut::kind`] reports it.
    #[wasm_bindgen(getter, js_name = kinds)]
    #[must_use]
    pub fn kinds(&self) -> Vec<u8> {
        self.kinds.clone()
    }

    /// Each cell's number, as [`CellOut::num`] reports it.
    #[wasm_bindgen(getter, js_name = numbers)]
    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        self.numbers.clone()
    }

    /// Each cell's style id, as [`CellOut::style`] reports it.
    #[wasm_bindgen(getter, js_name = styles)]
    #[must_use]
    pub fn styles(&self) -> Vec<u32> {
        self.styles.clone()
    }

    /// Entry in [`Self::strings`] per cell, or `-1` for a cell without text.
    #[wasm_bindgen(getter, js_name = textIndex)]
    #[must_use]
    pub fn text_index(&self) -> Vec<i32> {
        self.text_index.clone()
    }

    /// The text of each cell that has one, in cell order; [`Self::text_index`]
    /// gives a cell's entry.
    #[wasm_bindgen(getter, js_name = strings)]
    #[must_use]
    pub fn strings(&self) -> Vec<String> {
        self.strings.clone()
    }
}
