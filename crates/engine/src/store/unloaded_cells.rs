use wasm_bindgen::prelude::*;

use super::{prepare_rect_write, CellStore};
use crate::graph::DirtyRect;
use crate::sheet_handle::SheetHandle;
use crate::types::{cell_key, AbsCellKey};

#[wasm_bindgen]
impl CellStore {
    /// Undoes the loaded state a rolled-back write gave cells no page had brought.
    #[wasm_bindgen(js_name = unloadRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers"
    )]
    pub fn unload_range(&mut self, sheet: u32, r0: usize, c0: usize, r1: usize, c1: usize) {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get_mut(handle.index()) else {
            return;
        };
        if r1 >= data.cells.row_count() || c1 >= data.cells.n_cols() || !data.cells.is_paged() {
            return;
        }
        let Some(rect) = DirtyRect::new(r0, c0, r1, c1) else {
            return;
        };

        prepare_rect_write(data, rect);
        for (row, column) in (c0..=c1).flat_map(|column| (r0..=r1).map(move |row| (row, column))) {
            data.cells.unload_cell(row, column);
            if let Some(key) = cell_key(row, column) {
                self.graph.replace_entry(
                    &mut data.formulas,
                    &mut self.formula_slots,
                    AbsCellKey::from_local(handle, key),
                    None,
                );
            }
        }
    }
}
