//! Notes, links, merges and protected ranges, as JSON.

use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::to_json;
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;
use crate::moving_cells::edit_made_by;

#[wasm_bindgen]
impl CellStore {
    /// Makes a set of changes as JSON, or none of them. Returns
    /// `{"changed":[…],"undo":[…]}` or `{"refused":{"code":…}}`, see
    /// `crates/document/src/json_answers.rs`. With the code `not-loaded`, call it
    /// again when the family `objects` is there. With `made_by_peer`, a merge that
    /// meets a table goes, and is among `changed`; without, it is refused.
    #[wasm_bindgen(js_name = changeObjects)]
    pub fn change_objects(&mut self, changes: &str, made_by_peer: bool) -> String {
        self.0
            .store_for_old_calls()
            .change_objects_made_by(changes, edit_made_by(made_by_peer))
    }

    /// Adds the notes of a sheet that is opened, with ids that count up from
    /// `start`. `cells` holds the row and column of each, `texts` is a JSON list,
    /// and `shown` holds the positions of those that are always shown, in order.
    /// Returns `false`, adding none, when one can't be there.
    #[wasm_bindgen(js_name = openNotes)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the lists as they are, without building an object per call"
    )]
    pub fn open_notes(
        &mut self,
        sheet: u32,
        start: u32,
        cells: &[u32],
        texts: &str,
        shown: &[u32],
    ) -> bool {
        self.0
            .store_for_old_calls()
            .open_notes(sheet, start, cells, texts, shown)
    }

    /// `openNotes` for merges. `areas` holds the first row and column and the last
    /// row and column of each.
    #[wasm_bindgen(js_name = openMerges)]
    pub fn open_merges(&mut self, sheet: u32, start: u32, areas: &[u32]) -> bool {
        self.0
            .store_for_old_calls()
            .open_merges(sheet, start, areas)
    }

    /// The objects of one type on a sheet as a JSON list; `undefined` for a type
    /// or a sheet that doesn't exist.
    #[wasm_bindgen(js_name = sheetObjects)]
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        self.0.sheet_objects(sheet, object_type)
    }

    /// Where the objects of a list are after an edit that only shifted them, four
    /// numbers each: first row and column, last row and column. `undefined` when
    /// they need more than that; `sheetObjects` has everything.
    #[wasm_bindgen(js_name = sheetObjectAreas)]
    #[must_use]
    pub fn sheet_object_areas(&self, sheet: u32, object_type: &str) -> Option<Vec<u32>> {
        self.0.sheet_object_areas(sheet, object_type)
    }

    /// The rows from `first` to `last` that have settings, as a list of
    /// `{"firstIndex", "lastIndex", "settings"}`; empty for a missing sheet.
    #[wasm_bindgen(js_name = rowSettings)]
    #[must_use]
    pub fn row_settings(&self, sheet: u32, first: u32, last: u32) -> String {
        let rows = self.0.sheet_settings(sheet).map(|own| &own.rows);
        rows.zip(Lines::between(Axis::Row, first, last))
            .map_or_else(|| "[]".to_owned(), |(all, asked)| all.json_of(asked))
    }

    /// How many rows and columns of a sheet stay in sight, as `{"rowCount", "columnCount"}`.
    #[wasm_bindgen(js_name = frozenPanes)]
    #[must_use]
    pub fn frozen_panes(&self, sheet: u32) -> String {
        let settings = self.0.sheet_settings(sheet);
        to_json(&settings.map(|own| own.frozen).unwrap_or_default())
    }

    /// What the last edit that moved cells did, as `changeObjects` answers, with
    /// `afterMovingBack`; `undefined` when it touched no object.
    #[wasm_bindgen(js_name = takeMovedObjects)]
    pub fn take_moved_objects(&mut self) -> Option<String> {
        self.0.store_for_old_calls().take_moved_objects()
    }
}

/// Changes that an undo step holds, after a later edit of one sheet; `undefined`
/// when one of them can't be read, for want of the family `objects` for example,
/// or the edit can't exist. `edit` is what `formulaAfterEdit` takes.
#[wasm_bindgen(js_name = objectChangesAfterEdit)]
#[must_use]
pub fn object_changes_after_edit(changes: &str, sheet_id: &str, edit: &[u32]) -> Option<String> {
    sheetwrite_engine::object_changes_after_edit(changes, sheet_id, edit)
}

/// Which merges of a sheet go because they are on a table, by their positions, for a
/// file that is checked before it is opened. An area is its first row and column and its
/// last row and column. `undefined` when one can't be there.
#[wasm_bindgen(js_name = mergesOnTables)]
#[must_use]
pub fn merges_on_tables(tables: &[u32], merges: &[u32]) -> Option<Vec<u32>> {
    sheetwrite_document::positions_of_merges_on_tables(tables, merges)
}
