//! Copies of a range that can be put back or sent elsewhere.

use sheetwrite_engine::SheetHandle;
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::{javascript_error, JavaScriptBytes};

/// The saved formulas and spill anchors of one range, in a compact form you
/// can serialize. Offsets are row-major and sorted.
#[wasm_bindgen]
#[derive(Debug)]
pub struct SourceSnapshot(pub(crate) sheetwrite_engine::SourceSnapshot);

/// A copy of one rectangle of cells for undo history, used only by the store that made it.
///
/// Your app may keep this object in undo history, but it is not part of the
/// saved document. Its text lives in its own dictionary, apart from the store's
/// string pool. Formula text is written out when the copy is taken, so history
/// needs no record of sheet names.
#[wasm_bindgen]
#[derive(Debug)]
pub struct RangeSnapshot(pub(crate) sheetwrite_engine::RangeSnapshot);

#[wasm_bindgen]
impl CellStore {
    /// Rebuilds a range snapshot from the bytes `exportMemoryState` wrote, for
    /// the range that starts at row `row_start`, column `col_start` of `sheet`.
    /// Throws when the bytes are not a valid range transfer.
    #[wasm_bindgen(js_name = importRangeMemoryState)]
    pub fn import_range_memory_state(
        &self,
        bytes: js_sys::Uint8Array,
        sheet: u32,
        row_start: u32,
        col_start: u32,
    ) -> Result<RangeSnapshot, JsError> {
        let handle = SheetHandle::from_raw(sheet);
        let source = JavaScriptBytes(bytes);

        self.0
            .read_range_memory(&source, handle, row_start, col_start)
            .map(RangeSnapshot)
            .map_err(javascript_error)
    }

    /// Each cell payload of `snapshot` read as a number, row-major. Only
    /// number and boolean cells give meaningful values, and typed errors,
    /// whose number is their error slot.
    #[wasm_bindgen(js_name = snapshotNumbers)]
    pub fn snapshot_numbers(&self, snapshot: &RangeSnapshot) -> Vec<f64> {
        self.0.snapshot_numbers(&snapshot.0)
    }

    /// The text of each cell of `snapshot`, row-major; an empty string for a
    /// cell without text.
    #[wasm_bindgen(js_name = snapshotTexts)]
    pub fn snapshot_texts(&self, snapshot: &RangeSnapshot) -> Vec<String> {
        self.0.snapshot_texts(&snapshot.0)
    }

    /// Capture only the formulas of a rectangle. The returned opaque object is
    /// compact in formula count, not cell count.
    #[wasm_bindgen(js_name = captureSources)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
    )]
    pub fn capture_sources(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        rows: usize,
        columns: usize,
    ) -> Option<SourceSnapshot> {
        self.0
            .capture_sources(sheet, r0, c0, rows, columns)
            .map(SourceSnapshot)
    }

    /// Capture formulas and derived-spill identity for arbitrary row/column
    /// coordinates in one boundary crossing. Offsets follow the caller's
    /// row-major coordinate order.
    #[wasm_bindgen(js_name = captureSourcesForRows)]
    pub fn capture_sources_for_rows(
        &self,
        sheet: u32,
        rows: &[u32],
        columns: &[u32],
    ) -> Option<SourceSnapshot> {
        self.0
            .capture_sources_for_rows(sheet, rows, columns)
            .map(SourceSnapshot)
    }

    /// Sparse persisted-cell records. Each record starts with
    /// `[row, column, kind, number, style, string_id, source_length]`, where a
    /// typed error's number is its error slot and `source_length` is the UTF-8
    /// length of the cell's formula, 0 without one. The formula follows, packed
    /// into little-endian u32 words.
    #[wasm_bindgen(js_name = persistedCellData)]
    pub fn persisted_cell_data(&self, sheet: u32) -> Vec<f64> {
        self.0.persisted_cell_data(sheet)
    }

    /// Capture a dense rectangle into an opaque store-local history resource.
    #[wasm_bindgen(js_name = captureRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
    )]
    pub fn capture_range(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        rows: usize,
        columns: usize,
    ) -> Option<RangeSnapshot> {
        self.0
            .capture_range(sheet, r0, c0, rows, columns)
            .map(RangeSnapshot)
    }

    /// Restore a captured block at a destination of the same dimensions.
    #[wasm_bindgen(js_name = restoreRange)]
    pub fn restore_range(
        &mut self,
        sheet: u32,
        r0: usize,
        c0: usize,
        snapshot: &RangeSnapshot,
    ) -> bool {
        self.0.restore_range(sheet, r0, c0, &snapshot.0)
    }
}

#[wasm_bindgen]
impl RangeSnapshot {
    /// Transfer packed scalars and the local dictionary, never JS cell patches.
    #[wasm_bindgen(js_name = exportMemoryState)]
    #[must_use]
    pub fn export_memory_state(&self) -> Vec<u8> {
        self.0.export_memory_state()
    }

    /// Packed `[row, column]` pairs, relative to the range's first cell, of the
    /// cells with formula text; [`Self::formula_sources`] holds the text.
    #[wasm_bindgen(js_name = formulaOffsets)]
    #[must_use]
    pub fn formula_offsets(&self) -> Vec<u32> {
        self.0.formula_offsets()
    }

    /// The kind of each cell's stored value (`KIND_*`), one byte per cell,
    /// column by column.
    #[wasm_bindgen(js_name = kinds)]
    #[must_use]
    pub fn kinds(&self) -> Vec<u8> {
        self.0.kinds()
    }

    /// The style id of each cell, column by column, as in [`Self::kinds`].
    #[wasm_bindgen(js_name = styleIds)]
    #[must_use]
    pub fn style_ids(&self) -> Vec<u32> {
        self.0.style_ids()
    }

    /// Bytes the snapshot holds: cell data, its text and formulas. History
    /// counts it against its memory budget.
    #[wasm_bindgen(js_name = byteLength)]
    #[must_use]
    pub fn byte_length(&self) -> usize {
        self.0.byte_length()
    }

    /// The formula text of each cell in [`Self::formula_offsets`], in order.
    #[wasm_bindgen(js_name = formulaSources)]
    #[must_use]
    pub fn formula_sources(&self) -> Vec<String> {
        self.0.formula_sources()
    }
}

#[wasm_bindgen]
impl SourceSnapshot {
    /// Row-major offset, among the captured cells, of each cell with formula
    /// text, ascending; [`Self::formula_sources`] holds the matching text.
    #[wasm_bindgen(js_name = formulaOffsets)]
    #[must_use]
    pub fn formula_offsets(&self) -> Vec<u32> {
        self.0.formula_offsets()
    }

    /// The formula text of each cell in [`Self::formula_offsets`], in order.
    #[wasm_bindgen(js_name = formulaSources)]
    #[must_use]
    pub fn formula_sources(&self) -> Vec<String> {
        self.0.formula_sources()
    }

    /// One byte per captured cell, row-major: 1 where another cell's spill
    /// fills it. Empty when no captured cell is spill-filled.
    #[wasm_bindgen(js_name = spillDerived)]
    #[must_use]
    pub fn spill_derived(&self) -> Vec<u8> {
        self.0.spill_derived()
    }
}
