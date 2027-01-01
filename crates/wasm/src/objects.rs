//! Notes, links, merges and protected ranges, as JSON.

use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{to_json, SheetId, SheetSettings};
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

    /// All settings of a sheet, as a saved document has them: those of its rows and columns in
    /// runs of lines that are alike. The default ones for a missing sheet.
    #[wasm_bindgen(js_name = sheetSettings)]
    #[must_use]
    pub fn settings_of(&self, sheet_id: &str) -> String {
        let known = SheetId::new(sheet_id);
        let settings = known.as_ref().and_then(|own| self.0.settings_of(own));
        settings.map_or_else(|| to_json(&SheetSettings::default()), to_json)
    }

    /// How many rows and columns of a sheet stay in sight, as `{"rowCount", "columnCount"}`.
    #[wasm_bindgen(js_name = frozenPanes)]
    #[must_use]
    pub fn frozen_panes(&self, sheet: u32) -> String {
        let settings = self.0.sheet_settings(sheet);
        to_json(&settings.map(|own| own.frozen).unwrap_or_default())
    }

    /// All sheets in the order of their tabs, hidden ones too, as a list of
    /// `{"sheetId", "name", "visibility", "kind", "color"}`.
    #[wasm_bindgen(js_name = tabs)]
    #[must_use]
    pub fn tabs(&self) -> String {
        to_json(self.0.document_tabs())
    }

    /// What the last edit or load did to objects without being asked, as
    /// `changeObjects` answers, with `afterMovingBack` and `problems`; `undefined`
    /// when it touched no object.
    #[wasm_bindgen(js_name = takeSideEffects)]
    pub fn take_side_effects(&mut self) -> Option<String> {
        self.0.store_for_old_calls().take_side_effects()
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
