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
        self.set_plain(from_json(format)?);
        Ok(())
    }

    /// [`Self::set_plain_style`] for a style that is read already.
    pub fn set_plain(&mut self, style: Style) {
        self.styles.set_plain(style);
    }

    /// The number of a cell's whole format.
    ///
    /// # Errors
    ///
    /// Why the text is no style.
    pub fn style_number(&mut self, format: &str) -> Result<u32, RecordError> {
        Ok(self.add_style(from_json(format)?))
    }

    /// The number by which cells name the style.
    pub fn add_style(&mut self, style: Style) -> u32 {
        self.styles.add(style).number()
    }

    /// The numbers of what the cells look like after a change, where `shown` is what
    /// they show now: their own format, or that of their row or column.
    ///
    /// # Errors
    ///
    /// Why the text is no style. Then no number was given.
    pub fn changed_styles(&mut self, shown: &[u32], change: &str) -> Result<Vec<u32>, RecordError> {
        let laid_over: Style = from_json(change)?;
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

    /// Returns a JSON list. A number that nobody has given reads as the plain style.
    #[must_use]
    pub fn styles_as_json(&self, numbers: &[u32]) -> String {
        self.styles_as_list(numbers, to_json)
    }

    /// Returns the form that the painters read, with the colors of `theme`; without one, those of
    /// Excel's Office theme.
    #[must_use]
    pub fn painted_styles_as_json(&self, numbers: &[u32], theme: &[u32]) -> String {
        let colors = ThemePalette::new(theme).unwrap_or_default();
        self.styles_as_list(numbers, |style| style.painted_as_json(&colors))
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
