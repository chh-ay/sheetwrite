//! What cells show for their numbers.

use sheetwrite_engine::NumberFormat;
use wasm_bindgen::prelude::*;

use crate::javascript::{chosen_clock, javascript_error};

/// Without it a number must not show in US English in silence.
fn unknown_format() -> JsError {
    javascript_error("a number format or locale that the formatter was not given")
}

/// Shows numbers as cells do. It belongs to no workbook.
#[wasm_bindgen]
#[derive(Debug, Default)]
pub struct NumberFormatter(sheetwrite_engine::NumberFormatter);

#[wasm_bindgen]
impl NumberFormatter {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the locales added before with those of `packed`, as
    /// `findTextsFormats` takes them. Excel's own (en-US, en-GB, de-DE and
    /// fr-FR) need none. Throws when the table is not whole.
    #[wasm_bindgen(js_name = setLocales)]
    pub fn set_locales(&mut self, packed: Vec<String>) -> Result<(), JsError> {
        self.0
            .set_locales(&packed)
            .then_some(())
            .ok_or_else(|| javascript_error("malformed table of number locales"))
    }

    /// What the format `code` makes of a number: a decimal (0), a percentage
    /// (1), a date (2) or only a time (3).
    #[wasm_bindgen(js_name = numberForm)]
    #[must_use]
    pub fn number_form(&self, code: &str) -> u32 {
        self.0.number_form(code)
    }

    /// What a cell shows for a text in the format `code`.
    #[wasm_bindgen(js_name = showText)]
    #[must_use]
    pub fn show_text(&self, text: &str, code: &str) -> String {
        self.0.show_text(text, code)
    }

    /// Reads texts as Excel reads them when they are typed into cells in the
    /// format `code`, empty for General, of `locale`, empty for US English.
    /// They are parts of `text`: `spans`
    /// has where each starts and ends, in order. Two numbers for each: its kind (0 text, 1
    /// number, 2 boolean, 3 error, 4 formula) plus 8 times the place of its
    /// format in `entryFormats`; and its number, or 1 and 0 for TRUE and FALSE.
    #[wasm_bindgen(js_name = readEntries)]
    pub fn read_entries(
        &self,
        text: &str,
        spans: &[u32],
        code: &str,
        locale: &str,
    ) -> Result<Vec<f64>, JsError> {
        self.0
            .read_entries(text, spans, &NumberFormat { code, locale }, chosen_clock()?)
            .ok_or_else(unknown_format)
    }

    /// Reads the texts of a column of numbers, or of dates with `holds_dates`:
    /// two numbers for each, as [`Self::read_entries`] gives them.
    #[wasm_bindgen(js_name = readColumn)]
    pub fn read_column(
        &self,
        text: &str,
        spans: &[u32],
        holds_dates: bool,
    ) -> Result<Vec<f64>, JsError> {
        Ok(self
            .0
            .read_column(text, spans, holds_dates, chosen_clock()?))
    }

    /// The number formats typed text can give a cell, empty for General.
    #[wasm_bindgen(js_name = entryFormats)]
    pub fn entry_formats(&self, locale: &str) -> Result<Vec<String>, JsError> {
        self.0.entry_formats(locale).ok_or_else(unknown_format)
    }

    /// The texts of `numbers`. `formats` holds two strings for each format:
    /// its code, empty for General, and its locale's tag, empty for US
    /// English. `indices` names each number's format. `places` gives a
    /// General number's room in characters besides a minus sign, 0 for
    /// enough; it may be shorter.
    ///
    /// Returns where each text ends as little-endian `u32` counted in UTF-16
    /// units, then a byte per number with Excel's color number of its format
    /// section, 1 to 56, or 0, then all texts as UTF-8. A text of one `#`
    /// fills its cell.
    #[wasm_bindgen(js_name = showNumbers)]
    pub fn show_numbers(
        &self,
        numbers: &[f64],
        indices: &[u32],
        formats: Vec<String>,
        places: &[u8],
    ) -> Result<Vec<u8>, JsError> {
        let (pairs, _) = formats.as_chunks::<2>();
        let formats: Vec<NumberFormat<'_>> = pairs
            .iter()
            .map(|[code, locale]| NumberFormat { code, locale })
            .collect();

        self.0
            .show_numbers(numbers, indices, &formats, places)
            .ok_or_else(unknown_format)
    }
}
