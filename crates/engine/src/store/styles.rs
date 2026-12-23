//! The workbook's list of styles. Cells hold only their numbers.

use rustc_hash::FxHashMap;
use sheetwrite_document::{from_json, to_json, RecordError, Style, StyleId, ThemePalette};

use crate::store::CellStore;

impl CellStore {
    /// Sets what cells look like when nothing gives them a format.
    ///
    /// # Errors
    ///
    /// Why the text is no style.
    pub fn set_plain_style(&mut self, format: &str) -> Result<(), RecordError> {
        self.styles.set_plain(from_json(format)?);
        Ok(())
    }

    /// The number of a cell's whole format.
    ///
    /// # Errors
    ///
    /// Why the text is no style.
    pub fn style_number(&mut self, format: &str) -> Result<u32, RecordError> {
        let style: Style = from_json(format)?;
        Ok(self.styles.add(style).number())
    }

    /// The numbers of what the cells look like after a change, where `shown` is what
    /// they show now: their own format, or that of their row or column.
    ///
    /// # Errors
    ///
    /// Why the text is no style. Then no number was given.
    pub fn changed_styles(&mut self, shown: &[u32], change: &str) -> Result<Vec<u32>, RecordError> {
        let laid_over: Style = from_json(change)?;
        // A range has few different styles, however many cells it has.
        let mut known: FxHashMap<u32, u32> = FxHashMap::default();

        Ok(shown
            .iter()
            .map(|&number| {
                *known.entry(number).or_insert_with(|| {
                    let changed = self
                        .styles
                        .changed(StyleId::from_number(number), &laid_over);
                    changed.number()
                })
            })
            .collect())
    }

    /// The styles with these numbers as a JSON list. A number that nobody has given
    /// reads as the plain style.
    #[must_use]
    pub fn styles_as_json(&self, numbers: &[u32]) -> String {
        self.styles_as_list(numbers, to_json)
    }

    /// The same list in the form that the painters read, with the colors of `theme`.
    /// Without one they are those of Excel's Office theme.
    ///
    /// # Errors
    ///
    /// Why the text is no theme.
    pub fn painted_styles_as_json(
        &self,
        numbers: &[u32],
        theme: Option<&str>,
    ) -> Result<String, RecordError> {
        let colors: ThemePalette = theme.map(from_json).transpose()?.unwrap_or_default();
        Ok(self.styles_as_list(numbers, |style| style.painted_as_json(&colors)))
    }

    fn styles_as_list(&self, numbers: &[u32], as_json: impl Fn(&Style) -> String) -> String {
        let texts: Vec<_> = numbers
            .iter()
            .map(|&number| {
                let style = self.styles.get(StyleId::from_number(number));
                as_json(style.unwrap_or_else(|| self.styles.plain()))
            })
            .collect();

        format!("[{}]", texts.join(","))
    }
}

#[cfg(test)]
mod tests;
