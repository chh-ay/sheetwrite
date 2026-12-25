//! Reading and writing cells, one by one and in blocks.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// Result of a single-cell read.
#[wasm_bindgen]
#[derive(Debug)]
pub struct CellOut(pub(crate) sheetwrite_engine::CellOut);

/// Resolved values of a sparse coordinate batch, one entry per requested cell.
///
/// Every list holds one entry per cell, in the requested order. Text is stored
/// once: `text_index` names the cell's entry in `strings`, or `-1` when the cell
/// has no text, exactly like [`CellOut::string`] reports it.
#[wasm_bindgen]
#[derive(Debug)]
pub struct CellSnapshot(pub(crate) sheetwrite_engine::CellSnapshot);

#[wasm_bindgen]
impl CellStore {
    /// 0 unloaded, 1 loaded-empty, 2 loaded-value, 3 dirty local edit.
    #[wasm_bindgen(js_name = cellState)]
    pub fn cell_state(&self, sheet: u32, row: usize, column: usize) -> u8 {
        self.0.cell_state(sheet, row, column)
    }

    /// Writes the number `value` with style `style` to the cell at `row`,
    /// `column` of `sheet`.
    #[wasm_bindgen(js_name = setNumber)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export on the load path: JavaScript passes the cell and value as plain arguments, without building an object per cell"
    )]
    pub fn set_number(&mut self, sheet: u32, row: usize, column: usize, value: f64, style: u32) {
        self.0
            .store_for_old_calls()
            .set_number(sheet, row, column, value, style)
    }

    /// Writes the boolean `value` with style `style` to the cell at `row`,
    /// `column` of `sheet`.
    #[wasm_bindgen(js_name = setBool)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export on the load path: JavaScript passes the cell and value as plain arguments, without building an object per cell"
    )]
    pub fn set_bool(&mut self, sheet: u32, row: usize, column: usize, value: bool, style: u32) {
        self.0
            .store_for_old_calls()
            .set_bool(sheet, row, column, value, style)
    }

    /// Writes the error constant whose `FormulaError` slot is `slot`, such as
    /// a typed `#N/A`, with style `style` to the cell at `row`, `column` of
    /// `sheet`. Returns false, writing nothing, for a slot that names no error.
    ///
    /// @enginePublic Typed error constants complement the public scalar value setters.
    #[wasm_bindgen(js_name = setError)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars"
    )]
    pub fn set_error(
        &mut self,
        sheet: u32,
        row: usize,
        column: usize,
        slot: u32,
        style: u32,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .set_error(sheet, row, column, slot, style)
    }

    /// Writes the text `value` with style `style` to the cell at `row`, `column`
    /// of `sheet`.
    #[wasm_bindgen(js_name = setString)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export on the load path: JavaScript passes the cell and value as plain arguments, without building an object per cell"
    )]
    pub fn set_string(&mut self, sheet: u32, row: usize, column: usize, value: &str, style: u32) {
        self.0
            .store_for_old_calls()
            .set_string(sheet, row, column, value, style)
    }

    /// Empties the cell at `row`, `column` of `sheet`, removing its value or
    /// formula, and gives it style `style`.
    ///
    /// @enginePublic Scalar clearing complements the public scalar value setters.
    #[wasm_bindgen(js_name = clearCell)]
    pub fn clear_cell(&mut self, sheet: u32, row: usize, column: usize, style: u32) {
        self.0
            .store_for_old_calls()
            .clear_cell(sheet, row, column, style)
    }

    /// Clear a rectangle while independently controlling contents and style.
    #[wasm_bindgen(js_name = clearRange)]
    #[expect(
        clippy::too_many_arguments,
        clippy::fn_params_excessive_bools,
        reason = "wasm-bindgen export: JS passes flat scalars, typed arrays and booleans"
    )]
    pub fn clear_range(
        &mut self,
        sheet: u32,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
        contents: bool,
        style: bool,
    ) -> bool {
        self.0
            .store_for_old_calls()
            .clear_range(sheet, r0, c0, r1, c1, contents, style)
    }

    /// Unique style ids present in a rectangle; cost stays inside WASM.
    #[wasm_bindgen(js_name = rangeStyleIds)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet and rectangle as numbers, without building an object per call"
    )]
    pub fn range_style_ids(
        &self,
        sheet: u32,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
    ) -> Vec<u32> {
        self.0.range_style_ids(sheet, r0, c0, r1, c1)
    }

    /// Remap styles over a rectangle using parallel old/new id tables.
    #[wasm_bindgen(js_name = remapRangeStyles)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn remap_range_styles(
        &mut self,
        sheet: u32,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
        old_ids: &[u32],
        new_ids: &[u32],
    ) -> bool {
        self.0
            .store_for_old_calls()
            .remap_range_styles(sheet, r0, c0, r1, c1, old_ids, new_ids)
    }

    /// Single-cell read for interactions/tests — never the render hot path.
    #[wasm_bindgen(js_name = getCell)]
    pub fn get_cell(&self, sheet: u32, row: usize, column: usize) -> CellOut {
        CellOut(self.0.get_cell(sheet, row, column))
    }

    /// Parse and store a formula at `(row, column)`.
    ///
    /// Setters only mark cells dirty; they do not recompute formulas. The host
    /// recalculates once at the transaction barrier (`commitSources` or
    /// `recompute`), so a multi-cell edit performs one dependency-scoped pass
    /// instead of one full-sheet pass per setter. A successful parse returns
    /// the pre-write cached scalar; a parse rejection returns `0.0`, and a
    /// rejected write returns `NaN`.
    ///
    /// A rewrite that keeps every read and the array shape, such as a
    /// constant-only edit, leaves the dependency index as it is. Any other
    /// rewrite queues a patch that the next recompute applies to the index.
    /// Either way, that recompute visits just the edited formula and its
    /// dependents instead of every formula in the workbook.
    #[wasm_bindgen(js_name = setFormula)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export on the load path: JavaScript passes the cell, source and style as plain arguments, without building an object per cell"
    )]
    pub fn set_formula(
        &mut self,
        sheet: u32,
        row: usize,
        column: usize,
        source: &str,
        style: u32,
    ) -> f64 {
        self.0
            .store_for_old_calls()
            .set_formula(sheet, row, column, source, style)
    }

    /// The formula of the cell at `row`, `column` of `sheet` as written, with its
    /// leading `=`; `None` when the cell holds no formula.
    #[wasm_bindgen(js_name = formulaSource)]
    pub fn formula_source(&self, sheet: u32, row: usize, column: usize) -> Option<String> {
        self.0.formula_source(sheet, row, column)
    }

    /// The pool strings for `ids`, in order; an empty string for `NO_STRING`
    /// or an id the pool no longer holds.
    #[wasm_bindgen(js_name = poolStrings)]
    pub fn pool_strings(&self, ids: &[u32]) -> Vec<String> {
        self.0.pool_strings(ids)
    }

    /// Resolved values of a sparse coordinate list in one batched read.
    ///
    /// `rows` and `columns` are absolute coordinates and must have the same length;
    /// otherwise the result is `None`. Every entry reads exactly like
    /// [`Self::get_cell`], so a batched capture reports the values a per-cell
    /// read would.
    #[wasm_bindgen(js_name = cellSnapshots)]
    pub fn cell_snapshots(
        &self,
        sheet: u32,
        rows: &[u32],
        columns: &[u32],
    ) -> Option<CellSnapshot> {
        self.0
            .cell_snapshots(sheet, rows, columns)
            .map(CellSnapshot)
    }

    /// Write one sparse mixed transaction/page/snapshot block without
    /// allocating by logical rectangle size on paged sheets. A literal-only
    /// block finds repeated offsets with a compact bitset when the bitset is
    /// no larger than the entry list. Inside `beginPageLoad`, dirty paged
    /// cells are skipped; otherwise the whole sparse write is preflighted.
    /// The status codes are those of [`Self::set_block_packed`].
    ///
    /// Text arrives packed, as in [`Self::set_block_packed`]: `text_buf` holds
    /// the UTF-8 bytes of every `KIND_STRING` entry in entry order, and the
    /// n-th string entry owns `text_offsets[n]..text_offsets[n + 1]`. A block
    /// without strings passes an empty buffer and `&[0]`.
    #[wasm_bindgen(js_name = setSparseBlock)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_sparse_block(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        rows: usize,
        columns: usize,
        offsets: &[u32],
        kinds: &[u8],
        numbers: &[f64],
        text_buf: &[u8],
        text_offsets: &[u32],
        styles: &[u32],
        formula_offsets: &[u32],
        formula_sources: Vec<String>,
    ) -> u32 {
        self.0.store_for_old_calls().set_sparse_block(
            sheet,
            start_row,
            start_col,
            rows,
            columns,
            offsets,
            kinds,
            numbers,
            text_buf,
            text_offsets,
            styles,
            formula_offsets,
            formula_sources,
        )
    }

    /// Atomically write one row-major mixed literal/formula block whose text
    /// payload arrives packed instead of once per cell.
    ///
    /// `text_buf` holds the UTF-8 bytes of every `KIND_STRING` cell of `kinds`
    /// in cell-offset order. `text_offsets` carries their byte boundaries: the
    /// n-th string cell owns `text_offsets[n]..text_offsets[n + 1]`, and the
    /// last entry equals the buffer length, so a block without strings passes an
    /// empty buffer and `&[0]`. Literal strings are interned in cell-offset order;
    /// source-owned text slots are consumed without interning. The compact
    /// status is `0` success, `1` invalid shape/bounds, `2` invalid or duplicate
    /// source metadata, and `3` paged dirty-capacity rejection.
    #[wasm_bindgen(js_name = setBlockPacked)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_block_packed(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        rows: usize,
        columns: usize,
        kinds: &[u8],
        numbers: &[f64],
        text_buf: &[u8],
        text_offsets: &[u32],
        styles: &[u32],
        formula_offsets: &[u32],
        formula_sources: Vec<String>,
    ) -> u32 {
        self.0.store_for_old_calls().set_block_packed(
            sheet,
            start_row,
            start_col,
            rows,
            columns,
            kinds,
            numbers,
            text_buf,
            text_offsets,
            styles,
            formula_offsets,
            formula_sources,
        )
    }

    /// Atomically write one column-major mixed literal/formula block whose
    /// text payload arrives packed.
    ///
    /// This is [`Self::set_block_packed`] with the flat input arrays in the
    /// store's own column-major order: cell `(row, column)` sits at
    /// `column * rows + row`, so a columnar import can fill them column by column.
    /// Text packing, source metadata and every status code behave exactly as in
    /// [`Self::set_block_packed`].
    #[wasm_bindgen(js_name = setColumnBlockPacked)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_column_block_packed(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        rows: usize,
        columns: usize,
        kinds: &[u8],
        numbers: &[f64],
        text_buf: &[u8],
        text_offsets: &[u32],
        styles: &[u32],
        formula_offsets: &[u32],
        formula_sources: Vec<String>,
    ) -> u32 {
        self.0.store_for_old_calls().set_column_block_packed(
            sheet,
            start_row,
            start_col,
            rows,
            columns,
            kinds,
            numbers,
            text_buf,
            text_offsets,
            styles,
            formula_offsets,
            formula_sources,
        )
    }

    /// The style id of one cell: `0`, the default style, for a cell outside
    /// the sheet or not loaded yet, as `getCell` reports it. A write that
    /// keeps the cell's style reads only this, not the whole cell.
    #[wasm_bindgen(js_name = cellStyleId)]
    #[must_use]
    pub fn cell_style_id(&self, sheet: u32, row: usize, column: usize) -> u32 {
        self.0.cell_style_id(sheet, row, column)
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
        self.0.kind()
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
        self.0.num()
    }

    /// The text, for text cells, errors and cells still loading.
    #[wasm_bindgen(getter, js_name = string)]
    #[must_use]
    pub fn string(&self) -> Option<String> {
        self.0.string()
    }

    /// The cell's style id; 0 for a cell outside the sheet or still loading.
    #[wasm_bindgen(getter, js_name = style)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm_bindgen exports cannot be const"
    )]
    pub fn style(&self) -> u32 {
        self.0.style()
    }
}

#[wasm_bindgen]
impl CellSnapshot {
    /// The kind of each cell's value (`KIND_*`), as [`CellOut::kind`] reports it.
    #[wasm_bindgen(getter, js_name = kinds)]
    #[must_use]
    pub fn kinds(&self) -> Vec<u8> {
        self.0.kinds()
    }

    /// Each cell's number, as [`CellOut::num`] reports it.
    #[wasm_bindgen(getter, js_name = numbers)]
    #[must_use]
    pub fn numbers(&self) -> Vec<f64> {
        self.0.numbers()
    }

    /// Each cell's style id, as [`CellOut::style`] reports it.
    #[wasm_bindgen(getter, js_name = styles)]
    #[must_use]
    pub fn styles(&self) -> Vec<u32> {
        self.0.styles()
    }

    /// Entry in [`Self::strings`] per cell, or `-1` for a cell without text.
    #[wasm_bindgen(getter, js_name = textIndex)]
    #[must_use]
    pub fn text_index(&self) -> Vec<i32> {
        self.0.text_index()
    }

    /// The text of each cell that has one, in cell order; [`Self::text_index`]
    /// gives a cell's entry.
    #[wasm_bindgen(getter, js_name = strings)]
    #[must_use]
    pub fn strings(&self) -> Vec<String> {
        self.0.strings()
    }
}
