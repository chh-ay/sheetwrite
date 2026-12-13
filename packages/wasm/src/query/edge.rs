//! Data edges: where Ctrl+Arrow lands from a cell, in data order or in a view
//! order.

use super::*;

#[wasm_bindgen]
impl CellStore {
    /// Ctrl+Arrow destination: from `(row, column)` stepping by `(d_row, d_col)`
    /// (exactly one of them ±1), return the destination row (vertical moves) or
    /// column (horizontal moves), Google Sheets semantics:
    ///
    /// - current and adjacent cell non-empty → end of the contiguous non-empty
    ///   run;
    /// - otherwise → the next non-empty cell in that direction;
    /// - nothing ahead → the sheet edge.
    #[wasm_bindgen(js_name = dataEdge)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the cell and direction as numbers, without building an object per keypress"
    )]
    pub fn data_edge(
        &self,
        sheet: u32,
        row: usize,
        column: usize,
        d_row: i32,
        d_col: i32,
    ) -> u32 {
        let sheet = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(sheet) else {
            return 0;
        };
        if row >= data.cells.row_count()
            || column >= data.cells.n_cols()
            || data.cells.row_count() == 0
            || data.cells.n_cols() == 0
        {
            return 0;
        }

        let vertical = d_row != 0;
        let (position, limit, step) = if vertical {
            (row, data.cells.row_count(), d_row.signum() as isize)
        } else {
            (column, data.cells.n_cols(), d_col.signum() as isize)
        };

        // Column-major layout: vertical scans walk a contiguous column slice,
        // horizontal scans stride by `row_count`.
        let index_of = |scan_position: usize| -> usize {
            if vertical {
                column * data.cells.row_count() + scan_position
            } else {
                scan_position * data.cells.row_count() + row
            }
        };
        let occupied = |scan_position: usize| -> bool {
            data.cells.kind_at(index_of(scan_position)) != KIND_EMPTY
        };

        let last = limit - 1;
        let next = position as isize + step;
        if next < 0 || next as usize > last {
            return if step < 0 { 0 } else { last as u32 };
        }
        let next_index = next as usize;

        if occupied(position) && occupied(next_index) {
            // The last occupied cell of the run that starts at `next_index`.
            let mut run_end = next_index;
            let ahead = |cell: usize| {
                let next = cell as isize + step;
                (next >= 0 && next as usize <= last && occupied(next as usize))
                    .then_some(next as usize)
            };
            while let Some(next) = ahead(run_end) {
                run_end = next;
            }
            return run_end as u32;
        }

        let mut scan_position = next_index as isize;
        while scan_position >= 0 && scan_position as usize <= last {
            if occupied(scan_position as usize) {
                return scan_position as u32;
            }
            scan_position += step;
        }
        if step < 0 {
            0
        } else {
            last as u32
        }
    }

    /// `dataEdge` in a view order, where `order[i]` is the data row shown at
    /// view position `i` and `row` is a view position. A vertical move scans
    /// view positions and returns one; a horizontal move returns a column, as
    /// `dataEdge` does on the data row at `row`. 0 when the sheet, the
    /// position or the column does not exist.
    #[wasm_bindgen(js_name = dataEdgeOrdered)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the order, cell and direction as plain arguments, without building an object per keypress"
    )]
    pub fn data_edge_ordered(
        &self,
        sheet: u32,
        order: &[u32],
        row: usize,
        column: usize,
        d_row: i32,
        d_col: i32,
    ) -> u32 {
        let sheet = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(sheet) else {
            return 0;
        };
        if row >= order.len() || column >= data.cells.n_cols() {
            return 0;
        }
        if d_row == 0 {
            return self.data_edge(sheet, order[row] as usize, column, 0, d_col);
        }
        // A cell is occupied as `dataEdge` decides: a formula is data whatever
        // it returns, as in Excel.
        let occupied = |view: usize| {
            order.get(view).is_some_and(|&shown_row| {
                let data_row = shown_row as usize;
                data_row < data.cells.row_count()
                    && data
                        .cells
                        .kind_at(column * data.cells.row_count() + data_row)
                        != KIND_EMPTY
            })
        };
        edge_scan(row, order.len(), d_row.signum() as isize, occupied) as u32
    }
}

fn edge_scan(mut at: usize, limit: usize, step: isize, occupied: impl Fn(usize) -> bool) -> usize {
    if limit == 0 || step == 0 {
        return at.min(limit.saturating_sub(1));
    }
    let last = limit - 1;
    let next = at as isize + step;
    if next < 0 || next as usize > last {
        return if step < 0 { 0 } else { last };
    }
    let next_index = next as usize;
    if occupied(at) && occupied(next_index) {
        at = next_index;
        loop {
            let ahead = at as isize + step;
            if ahead < 0 || ahead as usize > last || !occupied(ahead as usize) {
                return at;
            }
            at = ahead as usize;
        }
    }
    let mut candidate = next_index as isize;
    while candidate >= 0 && candidate as usize <= last {
        if occupied(candidate as usize) {
            return candidate as usize;
        }
        candidate += step;
    }
    if step < 0 {
        0
    } else {
        last
    }
}
