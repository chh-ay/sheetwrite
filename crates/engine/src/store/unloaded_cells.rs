use wasm_bindgen::prelude::*;

use super::{prepare_rect_write, CellStore};
use crate::graph::DirtyRect;
use crate::sheet_handle::SheetHandle;
use crate::types::{cell_key, AbsCellKey, KIND_EMPTY};

#[wasm_bindgen]
impl CellStore {
    /// Row runs of one column inside `start_row..end_row` that a page or an edit is known to have
    /// brought, as flat `[start, end)` pairs in ascending order. A blank cell of a sheet that is
    /// not paged is in no run: the engine cannot tell it from one that was never loaded.
    #[wasm_bindgen(js_name = readSpans)]
    pub fn read_spans(
        &self,
        sheet: u32,
        start_row: usize,
        end_row: usize,
        column: usize,
    ) -> Vec<u32> {
        let Some(data) = self.sheets.get(SheetHandle::from_raw(sheet).index()) else {
            return Vec::new();
        };
        let cells = &data.cells;
        if !cells.contains_cell(start_row, column) {
            return Vec::new();
        }
        let knows_blanks = cells.is_paged() && !cells.is_local_paged();
        let is_read = |row: usize| {
            cells.is_loaded(row, column)
                && (knows_blanks
                    || cells.is_cell_dirty(row, column)
                    || cells.kind_at(cells.index(row, column)) != KIND_EMPTY)
        };

        let mut spans = Vec::new();
        let mut row = start_row;
        let end = end_row.min(cells.row_count());
        while row < end {
            let run_end = (row..end).find(|&next| !is_read(next)).unwrap_or(end);
            if run_end > row {
                spans.extend([row as u32, run_end as u32]);
            }
            row = run_end + 1;
        }
        spans
    }

    /// Undoes the loaded state a rolled-back write gave cells no page had brought.
    #[wasm_bindgen(js_name = unloadRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the rectangle as numbers"
    )]
    pub fn unload_range(&mut self, sheet: u32, r0: usize, c0: usize, r1: usize, c1: usize) {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get_mut(handle.index()) else {
            debug_assert!(false, "unloadRange: unknown sheet {sheet}");
            return;
        };
        debug_assert!(data.cells.is_paged(), "unloadRange: the sheet is not paged");
        debug_assert!(
            data.cells.contains_cell(r1, c1),
            "unloadRange: outside the sheet"
        );
        let Some(rect) = DirtyRect::new(r0, c0, r1, c1) else {
            debug_assert!(false, "unloadRange: not a rectangle");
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
