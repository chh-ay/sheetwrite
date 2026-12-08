//! Data edges: where Ctrl+Arrow lands from a cell, in data order or in a view
//! order.

use super::*;
use crate::convert::isize_from_i32;

#[wasm_bindgen]
impl CellStore {
    /// Ctrl+Arrow destination: from `(row, col)` stepping by `(d_row, d_col)`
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
    pub fn data_edge(&self, sheet: usize, row: usize, col: usize, d_row: i32, d_col: i32) -> u32 {
        let Some(s) = self.sheets.get(sheet) else {
            return 0;
        };
        if row >= s.cells.row_count()
            || col >= s.cells.n_cols()
            || s.cells.row_count() == 0
            || s.cells.n_cols() == 0
        {
            return 0;
        }

        let vertical = d_row != 0;
        let (position, limit, step) = if vertical {
            (row, s.cells.row_count(), isize_from_i32(d_row.signum()))
        } else {
            (col, s.cells.n_cols(), isize_from_i32(d_col.signum()))
        };

        // Column-major layout: vertical scans walk a contiguous column slice,
        // horizontal scans stride by `row_count`.
        let index_of = |p: usize| -> usize {
            if vertical {
                col * s.cells.row_count() + p
            } else {
                p * s.cells.row_count() + row
            }
        };
        let occupied = |p: usize| -> bool { s.cells.kind_at(index_of(p)) != KIND_EMPTY };

        let last = limit - 1;
        let next = position as isize + step;
        if next < 0 || next as usize > last {
            return if step < 0 { 0 } else { u32_from_usize(last) };
        }
        let next_index = next as usize;

        if occupied(position) && occupied(next_index) {
            let mut p = next_index;
            loop {
                let ahead = p as isize + step;
                if ahead < 0 || ahead as usize > last || !occupied(ahead as usize) {
                    return u32_from_usize(p);
                }
                p = ahead as usize;
            }
        }

        let mut p = next_index as isize;
        while p >= 0 && p as usize <= last {
            if occupied(p as usize) {
                return p as u32;
            }
            p += step;
        }
        if step < 0 {
            0
        } else {
            u32_from_usize(last)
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
        sheet: usize,
        order: &[u32],
        row: usize,
        col: usize,
        d_row: i32,
        d_col: i32,
    ) -> u32 {
        let Some(data) = self.sheets.get(sheet) else {
            return 0;
        };
        if row >= order.len() || col >= data.cells.n_cols() {
            return 0;
        }
        if d_row == 0 {
            return self.data_edge(sheet, usize_from_u32(order[row]), col, 0, d_col);
        }
        // A cell is occupied as `dataEdge` decides: a formula is data whatever
        // it returns, as in Excel.
        let occupied = |view: usize| {
            order.get(view).is_some_and(|&r| {
                let data_row = usize_from_u32(r);
                data_row < data.cells.row_count()
                    && data.cells.kind_at(col * data.cells.row_count() + data_row) != KIND_EMPTY
            })
        };
        u32_from_usize(edge_scan(
            row,
            order.len(),
            d_row.signum() as isize,
            occupied,
        ))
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
