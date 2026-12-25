//! Inserting, deleting, moving and reordering rows, columns and cells.

use sheetwrite_engine::MadeBy;
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

/// The formulas outside the edited cells that undoing an edit has to write
/// again, because the edit back does not restore them.
#[wasm_bindgen]
#[derive(Debug)]
pub struct LostFormulas(pub(crate) sheetwrite_engine::LostFormulas);

/// What undoing a move has to write again, because the move back does not
/// restore it.
#[wasm_bindgen]
#[derive(Debug)]
pub struct MoveLosses(pub(crate) sheetwrite_engine::MoveLosses);

pub(crate) const fn edit_made_by(peer: bool) -> MadeBy {
    if peer {
        MadeBy::Peer
    } else {
        MadeBy::ThisPerson
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Move the `rows` by `columns` block whose top-left cell is `row`, `column` of
    /// `sheet` so that it lands at `to_row`, `to_col` of `to_sheet`, as
    /// Excel's Cut and Paste does. The block keeps its values, styles and
    /// formulas, the cells it lands on are replaced, the cells it leaves are
    /// emptied, and references follow the cells (see the module docs).
    /// With `shift`, the move is Excel's Insert or Delete with Shift cells
    /// along one axis of one sheet: references follow that rule instead, and
    /// a deletion also empties the cells between where the block lands and
    /// where it starts.
    /// Spilled values belong to their formula: only its cell takes them along,
    /// and every other cell of the spill moves as an empty one.
    /// Status: `0` success, `1` invalid block, `3` resource limit (dirty
    /// capacity, or a cell write that failed), `5` an object that refuses the move.
    #[wasm_bindgen(js_name = moveCells)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block as numbers, without building an object per call"
    )]
    pub fn move_cells(
        &mut self,
        sheet: u32,
        row: usize,
        column: usize,
        rows: usize,
        columns: usize,
        to_sheet: u32,
        to_row: usize,
        to_col: usize,
        shift: bool,
    ) -> u32 {
        self.0.store_for_old_calls().move_cells(
            sheet, row, column, rows, columns, to_sheet, to_row, to_col, shift,
        )
    }

    /// The formulas outside both blocks and the names that the move back does not
    /// restore: a reference that became `#REF!`, or a range whose edge moved.
    /// Undo restores them, and both blocks, from a capture.
    #[wasm_bindgen(js_name = moveCellsLosses)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block as numbers, without building an object per call"
    )]
    pub fn move_cells_losses(
        &self,
        sheet: u32,
        row: usize,
        column: usize,
        rows: usize,
        columns: usize,
        to_sheet: u32,
        to_row: usize,
        to_col: usize,
        shift: bool,
    ) -> MoveLosses {
        MoveLosses(self.0.move_cells_losses(
            sheet, row, column, rows, columns, to_sheet, to_row, to_col, shift,
        ))
    }

    /// Move the rows of a rectangle: target row offset `i` gets the cells of
    /// source row offset `order[i]`, for the `columns` columns from `start_col`.
    /// `order` must be a permutation of `0..order.len()`. Status: `0`
    /// success, `1` invalid shape, bounds or order, `3` resource limit (dirty
    /// capacity, or a cell write that failed), `4` a spill range that the
    /// rectangle moves only in part, `5` an object that refuses the move. With
    /// `takes_spills_apart`, for a peer's sort and for undo, such a spill gives
    /// way instead, and its formula fills a new range after the sort.
    #[wasm_bindgen(js_name = permuteRows)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block and its order as plain arguments, without building an object per call"
    )]
    pub fn permute_rows(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        columns: usize,
        order: &[u32],
        takes_spills_apart: bool,
    ) -> u32 {
        self.0.store_for_old_calls().permute_rows(
            sheet,
            start_row,
            start_col,
            columns,
            order,
            takes_spills_apart,
        )
    }

    /// Move `count` whole rows from row `from`, so that the first of them is
    /// row `to` after the move, as Excel's Cut and Insert Cut Cells moves
    /// rows. Each cell keeps its value, style and formula, and every
    /// reference in the workbook follows the cells it names. Status: `0`
    /// success, `1` invalid rows, `3` resource limit (dirty capacity, or a
    /// cell write that failed), `5` an object that refuses the move. A peer's move takes a
    /// merge or a table apart where the person's own is refused.
    #[wasm_bindgen(js_name = moveRows)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the move as numbers, without building an object per call"
    )]
    pub fn move_rows(
        &mut self,
        sheet: u32,
        from: usize,
        count: usize,
        to: usize,
        made_by_peer: bool,
    ) -> u32 {
        self.0
            .store_for_old_calls()
            .move_rows(sheet, from, count, to, edit_made_by(made_by_peer))
    }

    /// Column counterpart of [`CellStore::move_rows`].
    #[wasm_bindgen(js_name = moveCols)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the move as numbers, without building an object per call"
    )]
    pub fn move_cols(
        &mut self,
        sheet: u32,
        from: usize,
        count: usize,
        to: usize,
        made_by_peer: bool,
    ) -> u32 {
        self.0
            .store_for_old_calls()
            .move_cols(sheet, from, count, to, edit_made_by(made_by_peer))
    }

    /// The formulas, at their cells before the move, and the names that a move
    /// back does not restore: a range that loses a moved row or column at its
    /// edge does not get it back. Undo restores them from a capture. Pass
    /// `columns` for a column move.
    #[wasm_bindgen(js_name = moveLosses)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the move as numbers, without building an object per call"
    )]
    pub fn move_losses(
        &self,
        sheet: u32,
        columns: bool,
        from: u32,
        count: u32,
        to: u32,
    ) -> MoveLosses {
        MoveLosses(self.0.move_losses(sheet, columns, from, count, to))
    }

    /// Offsets, row-major in the rectangle before the move, of the formula
    /// cells whose adjusted text the inverse order cannot restore: a
    /// reference that leaves the sheet becomes `#REF!`. Undo restores these
    /// cells from a capture, so their order does not matter. An invalid
    /// shape or order gives no offsets.
    #[wasm_bindgen(js_name = permuteRowsLosses)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block and its order as plain arguments, without building an object per call"
    )]
    pub fn permute_rows_losses(
        &self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        columns: usize,
        order: &[u32],
    ) -> Vec<u32> {
        self.0
            .permute_rows_losses(sheet, start_row, start_col, columns, order)
    }

    /// Where each row of `order` goes: entry `i` is the new row offset of
    /// source row offset `i`, which is also the order that moves every row
    /// back. Empty when `order` is not a permutation of `0..order.len()`.
    #[wasm_bindgen(js_name = rowOrderTargets)]
    pub fn row_order_targets(&self, order: &[u32]) -> Vec<u32> {
        self.0.row_order_targets(order)
    }

    /// Excel's current region around a cell, as `[top, left, bottom, right]`:
    /// the smallest rectangle that holds the cell and is bounded by empty rows
    /// and columns (cells that touch it at a corner count). The quick sort
    /// sorts this region. Empty for a cell outside the sheet.
    #[wasm_bindgen(js_name = currentRegion)]
    pub fn current_region(&self, sheet: u32, row: usize, column: usize) -> Vec<u32> {
        self.0.current_region(sheet, row, column)
    }

    /// Insert `count` rows at `at`. Returns the formulas that undo has to
    /// write again; `undefined`, changing nothing, when the sheet is missing or
    /// cannot hold the rows.
    #[wasm_bindgen(js_name = addRows)]
    pub fn add_rows(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.0
            .store_for_old_calls()
            .add_rows(sheet, at, count)
            .map(LostFormulas)
    }

    /// Remove `count` rows from `at`, as many as the sheet has. Returns the
    /// formulas outside them that undo has to write again; `undefined`, changing
    /// nothing, when the sheet is missing or the edit is refused.
    ///
    /// With `made_by_peer`, a peer's document has lost the rows already, so no object
    /// refuses.
    #[wasm_bindgen(js_name = removeRows)]
    pub fn remove_rows(
        &mut self,
        sheet: u32,
        at: usize,
        count: usize,
        made_by_peer: bool,
    ) -> Option<LostFormulas> {
        self.0
            .store_for_old_calls()
            .remove_rows_made_by(sheet, at, count, edit_made_by(made_by_peer))
            .map(LostFormulas)
    }

    /// Insert `count` columns at `at`. Returns the formulas that undo has
    /// to write again; `undefined`, changing nothing, when the sheet is missing
    /// or cannot hold the columns.
    #[wasm_bindgen(js_name = insertCols)]
    pub fn insert_cols(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.0
            .store_for_old_calls()
            .insert_cols(sheet, at, count)
            .map(LostFormulas)
    }

    /// Remove `count` columns from `at`, as many as the sheet has. Returns the
    /// formulas outside them that undo has to write again; `undefined`, changing
    /// nothing, when the sheet is missing or the edit is refused.
    #[wasm_bindgen(js_name = removeCols)]
    pub fn remove_cols(&mut self, sheet: u32, at: usize, count: usize) -> Option<LostFormulas> {
        self.0
            .store_for_old_calls()
            .remove_cols(sheet, at, count)
            .map(LostFormulas)
    }

    /// Sets the number of rows of a sheet by adding or taking the last ones.
    /// Unlike `addRows` and `removeRows` there, this changes no reference.
    /// Returns `false`, changing nothing, when a row to take holds something or
    /// the sheet cannot hold the new ones.
    #[wasm_bindgen(js_name = resizeRows)]
    pub fn resize_rows(&mut self, sheet: u32, length: usize) -> bool {
        self.0.store_for_old_calls().resize_rows(sheet, length)
    }

    /// `resizeRows` for columns.
    #[wasm_bindgen(js_name = resizeColumns)]
    pub fn resize_columns(&mut self, sheet: u32, length: usize) -> bool {
        self.0.store_for_old_calls().resize_columns(sheet, length)
    }
}

#[wasm_bindgen]
impl LostFormulas {
    /// Three numbers for each cell: its sheet, row and column before the edit.
    #[wasm_bindgen(js_name = cells)]
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        self.0.cells()
    }

    /// The text of each formula, in the order of the cells.
    #[wasm_bindgen(js_name = sources)]
    #[must_use]
    pub fn sources(&self) -> Vec<String> {
        self.0.sources()
    }
}

#[wasm_bindgen]
impl MoveLosses {
    /// Three numbers for each formula cell: its sheet, row and column.
    #[wasm_bindgen(js_name = cells)]
    #[must_use]
    pub fn cells(&self) -> Vec<u32> {
        self.0.cells()
    }

    /// Each defined name after its sheet and a line break; the sheet is empty
    /// for a name of the workbook.
    #[wasm_bindgen(js_name = names)]
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.0.names()
    }
}
