//! Sheets: adding, naming and ordering them, their hidden rows and links to other workbooks.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::javascript::javascript_error;

#[wasm_bindgen]
impl CellStore {
    /// Add the sheet `sheet` of the linked workbook `book` (its file name,
    /// such as `Budget.xlsx`) and return its handle. Set its cached values
    /// with the cell setters on that handle. When the store already holds
    /// that sheet, names compared without case, this returns its handle and
    /// changes nothing.
    ///
    /// Formulas that already name the sheet read it from now on; until a
    /// sheet is added, a reference to it is `#REF!`.
    #[wasm_bindgen(js_name = addExternalSheet)]
    pub fn add_external_sheet(
        &mut self,
        book: &str,
        sheet: &str,
        n_cols: usize,
        row_count: usize,
    ) -> Result<u32, JsError> {
        self.0
            .new_external_sheet(book, sheet, n_cols, row_count)
            .map_err(javascript_error)
    }

    /// Remove the sheet `sheet` of the linked workbook `book` and its values.
    /// Formulas that read it keep their text and show `#REF!` until the sheet
    /// is added again. Returns `false` when the store does not hold it.
    #[wasm_bindgen(js_name = removeExternalSheet)]
    pub fn remove_external_sheet(&mut self, book: &str, sheet: &str) -> bool {
        self.0.remove_external_sheet(book, sheet)
    }

    /// Replaces the hidden rows of `sheet`. `manual` holds the rows that the
    /// user or a collapsed row group hides, packed `[first, last]` inclusive
    /// row pairs in ascending order without overlap. `kept` holds the rows
    /// that the filters keep, ascending, or is `None` when no filter is on;
    /// every other row is hidden by a filter. Passing the kept rows, which the
    /// view already has, spares the caller listing the hidden ones. Returns
    /// `false`, and changes nothing, for a missing sheet, invalid pairs, or
    /// kept rows out of order or past the sheet.
    ///
    /// A change marks dirty every SUBTOTAL or AGGREGATE formula that can read
    /// the sheet; no other formula recalculates. Inside a mutation or a page
    /// load, `commitSources` recalculates them with the other edits of the
    /// batch; otherwise this call does.
    #[wasm_bindgen(js_name = setRowVisibility)]
    pub fn set_row_visibility(
        &mut self,
        sheet: u32,
        manual: &[u32],
        kept: Option<Vec<u32>>,
    ) -> bool {
        self.0.set_row_visibility(sheet, manual, kept)
    }

    /// Whether a formula may read the rows that views hide: a cell formula
    /// that calls SUBTOTAL or AGGREGATE, or a conditional-format formula rule.
    /// While none does, the host may hold back `setRowVisibility` and send
    /// the rows once one does; a formula previewed with `previewFormula`
    /// needs them sent first.
    #[wasm_bindgen(js_name = readsRowVisibility)]
    pub fn reads_row_visibility(&self) -> bool {
        self.0.reads_row_visibility()
    }

    /// Allocate a sheet grid and return its numeric handle. `expected_cells` is how
    /// many cells the caller is about to fill, when it knows: a large sheet with
    /// few of them then takes memory only for the parts it uses.
    #[wasm_bindgen(js_name = addSheet)]
    pub fn add_sheet(
        &mut self,
        n_cols: usize,
        row_count: usize,
        expected_cells: Option<usize>,
    ) -> Result<u32, JsError> {
        match expected_cells {
            Some(cells) => self.0.new_sheet_to_fill(n_cols, row_count, cells),
            None => self.0.new_sheet(n_cols, row_count),
        }
        .map_err(javascript_error)
    }

    /// How many cells of the workbook have content or a format of their own. It
    /// looks at every cell.
    #[wasm_bindgen(js_name = storedCells)]
    pub fn stored_cells(&self) -> usize {
        self.0.stored_cells()
    }

    /// At least as many as `storedCells`, without a look at the cells.
    #[wasm_bindgen(js_name = storedCellsAtMost)]
    pub fn stored_cells_at_most(&self) -> usize {
        self.0.stored_cells_at_most()
    }

    /// Like `storedCells`, for the cells from (`r0`, `c0`) to (`r1`, `c1`).
    #[wasm_bindgen(js_name = storedCellsIn)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the range as numbers, without building an object per call"
    )]
    pub fn stored_cells_in(&self, sheet: u32, r0: usize, c0: usize, r1: usize, c1: usize) -> usize {
        self.0.stored_cells_in(sheet, r0, c0, r1, c1)
    }

    /// Allocate a logical sheet whose cell chunks materialize on page load or edit.
    #[wasm_bindgen(js_name = addPagedSheet)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the sheet's shape and budgets as numbers, without building an object per call"
    )]
    pub fn add_paged_sheet(
        &mut self,
        n_cols: usize,
        row_count: usize,
        chunk_rows: usize,
        byte_budget: usize,
        max_dirty_cells: usize,
    ) -> Result<u32, JsError> {
        self.0
            .new_paged_sheet(n_cols, row_count, chunk_rows, byte_budget, max_dirty_cells)
            .map_err(javascript_error)
    }

    /// Gives the live `sheet` its stable `id` and display `name`, replacing
    /// earlier ones. Returns false, changing nothing, when another sheet holds
    /// `id` or the name is refused (see `admitted_sheet_name_key`).
    #[wasm_bindgen(js_name = setSheetName)]
    pub fn set_sheet_name(&mut self, sheet: u32, id: &str, name: &str) -> bool {
        self.0.set_sheet_name(sheet, id, name)
    }

    /// Rename a live stable sheet handle and rewrite every resolved formula AST
    /// reference. Returns false, changing nothing, when `id` is not the sheet's
    /// or the name is refused (see `admitted_sheet_name_key`).
    #[wasm_bindgen(js_name = renameSheet)]
    pub fn rename_sheet(&mut self, sheet: u32, id: &str, name: &str) -> bool {
        self.0.rename_sheet(sheet, id, name)
    }

    /// Tombstone a stable sheet handle and invalidate every formula reference to it.
    #[wasm_bindgen(js_name = removeSheet)]
    pub fn remove_sheet(&mut self, sheet: u32) -> bool {
        self.0.remove_sheet(sheet)
    }

    /// Gives the sheet added last the handle of the removed sheet `retired`
    /// and drops its own. The host calls it, before it names the sheet, when
    /// it adds back a sheet it removed: undoing the removal, or applying
    /// another client's restore. A sheet then keeps one handle for as long as
    /// the store lives, so what still holds the handle (a range snapshot's
    /// references, a conditional format's formula, the host's maps) reads the
    /// same sheet again.
    #[wasm_bindgen(js_name = reviveSheet)]
    pub fn revive_sheet(&mut self, retired: u32) {
        self.0.revive_sheet(retired)
    }

    /// Set the workbook tab order: every live sheet handle exactly once.
    /// 3-D references such as `Sheet1:Sheet3!A1` span the tabs between their
    /// endpoints, so formulas whose span changed are re-placed, their
    /// dependencies patched, and their results recomputed. Rejects an order
    /// that omits, repeats or adds a handle.
    #[wasm_bindgen(js_name = setSheetOrder)]
    pub fn set_sheet_order(&mut self, order: &[u32]) -> bool {
        self.0.set_sheet_order(order)
    }

    /// Row and column pairs of the formulas on `sheet` that hold a 3-D
    /// reference. A tab move can rewrite their text, so the host records
    /// their sources before the move to undo it exactly.
    #[wasm_bindgen(js_name = sheetSpanFormulaCells)]
    pub fn sheet_span_formula_cells(&self, sheet: u32) -> Vec<u32> {
        self.0.sheet_span_formula_cells(sheet)
    }

    /// Sheet, row and column of each formula that refers to a sheet called
    /// `name` while the workbook has none. The sheet that gets the name
    /// connects them, so the host records their sources before to undo it
    /// exactly.
    #[wasm_bindgen(js_name = formulasAwaitingSheet)]
    pub fn formulas_awaiting_sheet(&self, name: &str) -> Vec<u32> {
        self.0.formulas_awaiting_sheet(name)
    }

    /// Rows in `sheet`; 0 when there is no such sheet.
    ///
    /// @enginePublic Engine hosts can read sheet dimensions without core metadata.
    #[wasm_bindgen(js_name = rowCount)]
    pub fn row_count(&self, sheet: u32) -> usize {
        self.0.row_count(sheet)
    }

    /// Columns in `sheet`; 0 when there is no such sheet.
    ///
    /// @enginePublic Engine hosts can read sheet dimensions without core metadata.
    #[wasm_bindgen(js_name = colCount)]
    pub fn col_count(&self, sheet: u32) -> usize {
        self.0.col_count(sheet)
    }
}
