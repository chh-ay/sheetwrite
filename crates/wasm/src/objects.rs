//! Notes, links, merges and protected ranges, as JSON.

use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{to_json, HeightSource, SheetId, SheetSettings};
use sheetwrite_engine::RowSize;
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
    /// or a sheet that doesn't exist. It reads no formula of a workbook that was just opened.
    #[wasm_bindgen(js_name = sheetObjects)]
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        self.0.workbook().sheet_objects(sheet, object_type)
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

    /// The settings of a sheet, as a saved document has them, but without `rows`, which can be
    /// very long: `rowSizes` has their heights. The default ones for a missing sheet.
    ///
    /// @enginePublic The grid that will draw from it isn't published yet.
    #[wasm_bindgen(js_name = sheetSettings)]
    #[must_use]
    pub fn settings_of(&self, sheet_id: &str) -> String {
        let known = SheetId::new(sheet_id);
        let document = self.0.workbook().document();
        let settings = known.as_ref().and_then(|own| document.settings(own));
        to_json(&settings.map_or_else(SheetSettings::default, SheetSettings::without_rows))
    }

    /// The rows that are shown differently than the `lineDefaults` of the sheet say, in order, as
    /// four numbers for each run of them: the first and the last row, the height in points, and 1
    /// if somebody has set that height, so that it doesn't fit its texts. Rows that are hidden,
    /// for whatever reason, have the height 0. Where `hidesRows` is on, these are all rows that are
    /// shown, and the height is -1 for the default one.
    ///
    /// @enginePublic The grid that will draw from it isn't published yet.
    #[wasm_bindgen(js_name = rowSizes)]
    #[must_use]
    pub fn row_sizes(&self, sheet_id: &str) -> Vec<f64> {
        let known = SheetId::new(sheet_id);
        let sizes = known.map_or_else(Vec::new, |own| self.0.workbook().row_sizes(&own));
        let runs = sizes.into_iter().flat_map(|(lines, size)| {
            let (height, is_set) = match size {
                RowSize::Hidden => (0.0, false),
                RowSize::AsByDefault => (-1.0, false),
                RowSize::Own(own) => (own.points.get(), own.source == HeightSource::Set),
            };
            let (first, last) = (f64::from(lines.first()), f64::from(lines.last()));
            [first, last, height, f64::from(u8::from(is_set))]
        });
        runs.collect()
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
    ///
    /// @enginePublic The grid that will draw from it isn't published yet.
    #[wasm_bindgen(js_name = tabs)]
    #[must_use]
    pub fn tabs(&self) -> String {
        to_json(self.0.workbook().document().tabs())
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
