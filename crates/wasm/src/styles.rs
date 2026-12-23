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
        self.0.set_plain_style(format).map_err(|error| told(&error))
    }

    /// The number of a cell's whole format.
    #[wasm_bindgen(js_name = styleNumber)]
    pub fn style_number(&mut self, format: &str) -> Result<u32, JsError> {
        self.0.style_number(format).map_err(|error| told(&error))
    }

    /// The numbers of what cells look like after a change, from those of what they
    /// show now.
    #[wasm_bindgen(js_name = changedStyles)]
    pub fn changed_styles(&mut self, shown: &[u32], change: &str) -> Result<Vec<u32>, JsError> {
        let changed = self.0.changed_styles(shown, change);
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
    pub fn painted_styles_as_json(
        &self,
        numbers: &[u32],
        theme: Option<String>,
    ) -> Result<String, JsError> {
        let painted = self.0.painted_styles_as_json(numbers, theme.as_deref());
        painted.map_err(|error| told(&error))
    }
}

/// What a cell with this style looks like, as `paintedStylesAsJson` says it. The style
/// gets no number, so it can be one that a dialog only previews.
#[wasm_bindgen(js_name = styleLook)]
pub fn style_look(style: &str, theme: Option<String>) -> Result<String, JsError> {
    let look = || {
        let colors: Option<ThemePalette> = theme.as_deref().map(from_json).transpose()?;
        let format: Style = from_json(style)?;
        Ok(format.painted_as_json(&colors.unwrap_or_default()))
    };
    look().map_err(|error| told(&error))
}

/// What is wrong with a style, or nothing. The first line is the path of the property,
/// empty for the whole style; the rest says it in words.
#[must_use]
#[wasm_bindgen(js_name = styleProblem)]
pub fn style_problem_of(style: &str) -> Option<String> {
    let error = from_json::<Style>(style).err()?;
    let problem = style_problem(&error);
    let path = error.field().unwrap_or_default();
    Some(format!("{path}\n{} {}", problem.message, problem.hint))
}

/// The code of a number format that Excel has built in, by its number.
#[must_use]
#[wasm_bindgen(js_name = builtInFormatCode)]
pub fn built_in_format_code(number: u8) -> Option<String> {
    let format = BuiltInFormat::new(number)?;
    format.code().map(str::to_owned)
}

fn told(error: &RecordError) -> JsError {
    let problem = style_problem(error);
    JsError::new(&format!("{} {}", problem.message, problem.hint))
}
