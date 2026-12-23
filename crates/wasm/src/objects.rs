//! Notes, links, merges and protected ranges, as JSON.

use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

#[wasm_bindgen]
impl CellStore {
    /// Makes a set of changes as JSON, or none of them. Returns
    /// `{"changed":[…],"undo":[…]}` or `{"refused":{"code":…}}`, see
    /// `crates/document/src/json_answers.rs`. With the code `not-loaded`, call it
    /// again when the family `objects` is there.
    #[wasm_bindgen(js_name = changeObjects)]
    pub fn change_objects(&mut self, changes: &str) -> String {
        self.0.change_objects(changes)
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
        self.0.open_notes(sheet, start, cells, texts, shown)
    }

    /// `openNotes` for merges. `areas` holds the first row and column and the last
    /// row and column of each.
    #[wasm_bindgen(js_name = openMerges)]
    pub fn open_merges(&mut self, sheet: u32, start: u32, areas: &[u32]) -> bool {
        self.0.open_merges(sheet, start, areas)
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

    /// The cells that protected ranges close to operations of someone with these
    /// `permissions`, a JSON list, with the workbook as it is now; `undefined` when
    /// they close none. The answer is `{"refused":[{"operation":0,"code":"locked",
    /// "rangeId":"r1","message":"…","areas":[…]}]}`, with the first row and column and
    /// the last row and column of each area. `"changesLocks":1` in it says that
    /// operation 1 can change the answers for the later ones.
    ///
    /// `touched` has seven numbers for each area that an operation touches: which
    /// operation it is, what it does there (0 writes cells, 1 removes them, 2 moves
    /// whole rows or columns, 3 sorts rows, 4 cuts), the sheet, the first row and
    /// column, and the last row and column. A cut has a second entry for the cells it
    /// is pasted on.
    #[wasm_bindgen(js_name = refusedChanges)]
    pub fn refused_changes(&mut self, touched: &[u32], permissions: &str) -> Option<String> {
        self.0.refused_changes(touched, permissions)
    }

    /// How many rows and columns of a sheet are frozen. A merge can't be drawn
    /// across their edge, so an edit that would move one there is refused.
    #[wasm_bindgen(js_name = setFrozenLines)]
    pub fn set_frozen_lines(&mut self, sheet: u32, rows: u32, columns: u32) {
        self.0.set_frozen_lines(sheet, rows, columns);
    }

    /// What the last edit that moved cells did, as `changeObjects` answers, with
    /// `afterMovingBack`; `undefined` when it touched no object.
    #[wasm_bindgen(js_name = takeMovedObjects)]
    pub fn take_moved_objects(&mut self) -> Option<String> {
        self.0.take_moved_objects()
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
