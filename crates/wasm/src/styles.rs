//! The workbook's list of styles, as JSON.

use sheetwrite_document::{from_json, style_problem};
use sheetwrite_document::{BuiltInFormat, RecordError, Style, ThemePalette};
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

#[wasm_bindgen]
impl CellStore {
    /// Sets what cells look like when nothing gives them a format.
    #[wasm_bindgen(js_name = setPlainStyle)]
    pub fn set_plain_style(&mut self, format: &str) -> Result<(), JsError> {
        self.0
            .store_for_old_calls()
            .set_plain_style(format)
            .map_err(|error| told(&error))
    }

    /// Changes the formats and number locales of columns: a JSON list of
    /// `{"firstIndex", "lastIndex", "settings"}`, in ascending order. Returns `false`
    /// for a sheet without an id.
    #[wasm_bindgen(js_name = changeColumns)]
    pub fn change_columns(&mut self, sheet: u32, patches: &str) -> Result<bool, JsError> {
        let changed = self.0.store_for_old_calls().change_columns(sheet, patches);
        changed.map_err(|error| told(&error))
    }

    /// The number of a cell's whole format.
    #[wasm_bindgen(js_name = styleNumber)]
    pub fn style_number(&mut self, format: &str) -> Result<u32, JsError> {
        self.0
            .store_for_old_calls()
            .style_number(format)
            .map_err(|error| told(&error))
    }

    /// The numbers of what cells look like after a change, from those of what they
    /// show now.
    #[wasm_bindgen(js_name = changedStyles)]
    pub fn changed_styles(&mut self, shown: &[u32], change: &str) -> Result<Vec<u32>, JsError> {
        let changed = self.0.store_for_old_calls().changed_styles(shown, change);
        changed.map_err(|error| told(&error))
    }

    /// The styles with these numbers, as a JSON list. A number keeps its style while
    /// the workbook is open, so ask once for each.
    #[wasm_bindgen(js_name = stylesAsJson)]
    pub fn styles_as_json(&self, numbers: &[u32]) -> String {
        self.0.styles_as_json(numbers)
    }

    /// The same list for the painters: colors as `#rrggbb` from the workbook's theme,
    /// sizes in CSS pixels. Ask again when the theme changes.
    #[wasm_bindgen(js_name = paintedStylesAsJson)]
    #[must_use]
    pub fn painted_styles_as_json(&self, numbers: &[u32], theme: &[u32]) -> String {
        self.0.painted_styles_as_json(numbers, theme)
    }
}

/// What a cell with this style looks like, as `paintedStylesAsJson` says it. The style
/// gets no number, so it can be one that a dialog only previews.
#[wasm_bindgen(js_name = styleLook)]
pub fn style_look(style: &str, theme: &[u32]) -> Result<String, JsError> {
    let format: Style = from_json(style).map_err(|error| told(&error))?;
    Ok(format.painted_as_json(&ThemePalette::new(theme).unwrap_or_default()))
}

/// What is wrong with a style, or nothing. The first line is the path of the property,
/// empty for the whole style; the rest says it in words.
#[must_use]
#[wasm_bindgen(js_name = styleProblem)]
pub fn style_problem_of(style: &str) -> Option<String> {
    let error = from_json::<Style>(style).err()?;
    let path = error.field().unwrap_or_default();
    Some([path, "\n", &style_problem(&error)].concat())
}

/// The code of a number format that Excel has built in, by its number.
#[must_use]
#[wasm_bindgen(js_name = builtInFormatCode)]
pub fn built_in_format_code(number: u8) -> Option<String> {
    let format = BuiltInFormat::new(number)?;
    format.code().map(str::to_owned)
}

fn told(error: &RecordError) -> JsError {
    JsError::new(&style_problem(error))
}
