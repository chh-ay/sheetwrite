//! The styles of a workbook. Each has one number, which cells, rows and columns hold.

use rustc_hash::FxHashMap;
use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::number::number_conversion::usize_from_u32;

use super::Style;
use crate::record::to_json;

/// Excel opens a workbook with 65,430 cell formats and refuses one with 65,431.
pub const CELL_FORMATS_MAX: usize = 65_430;

/// A number means the same style for as long as the workbook is open, and nothing in
/// another workbook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StyleId(u32);

impl StyleId {
    /// The place has no format of its own, so a cell shows that of its row, then that
    /// of its column.
    pub const NOT_LISTED: Self = Self(0);
    /// The place has a format, and it is the workbook's plain one: it hides that of the
    /// row and the column.
    pub const PLAIN: Self = Self(1);

    #[must_use]
    pub const fn from_number(number: u32) -> Self {
        Self(number)
    }

    #[must_use]
    pub const fn number(self) -> u32 {
        self.0
    }
}

/// Equal formats have one number, so neighbours that look the same join into one run.
#[derive(Clone, Debug)]
pub struct StyleTable {
    /// The first is that of [`StyleId::PLAIN`], which Excel calls "Normal".
    styles: Vec<Style>,
    /// By a format's text: equal formats are written alike.
    ids: FxHashMap<Box<str>, StyleId>,
}

impl Default for StyleTable {
    fn default() -> Self {
        let plain = Style::default();
        let ids = FxHashMap::from_iter([(to_json(&plain).into(), StyleId::PLAIN)]);
        Self {
            styles: vec![plain],
            ids,
        }
    }
}

impl StyleTable {
    /// What a cell looks like when neither it nor its row or column has a format.
    #[must_use]
    pub fn plain(&self) -> &Style {
        &self.styles[0]
    }

    /// Changes the look of every plain cell. All other numbers keep their style.
    pub fn set_plain(&mut self, format: Style) {
        self.ids.remove(to_json(self.plain()).as_str());

        let plain = format.as_whole_format();
        self.ids.insert(to_json(&plain).into(), StyleId::PLAIN);
        self.styles[0] = plain;
    }

    /// The number of a cell's whole format. It is never [`StyleId::NOT_LISTED`].
    pub fn add(&mut self, format: Style) -> StyleId {
        let whole = format.as_whole_format();
        let text = to_json(&whole);
        if let Some(known) = self.ids.get(text.as_str()) {
            return *known;
        }

        self.styles.push(whole);
        let id = StyleId(u32_from_usize(self.styles.len()));
        self.ids.insert(text.into(), id);
        id
    }

    /// `None` for [`StyleId::NOT_LISTED`] and for a number that this workbook hasn't
    /// given.
    #[must_use]
    pub fn get(&self, id: StyleId) -> Option<&Style> {
        let place = usize_from_u32(id.0).checked_sub(1)?;
        self.styles.get(place)
    }

    /// In the order of their numbers, without the plain one. Added to an empty list in
    /// this order, each gets its number again.
    pub fn formats(&self) -> impl Iterator<Item = &Style> {
        self.styles.iter().skip(1)
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        self.styles.len()
    }

    /// Forgets those after the first `count`. No cell may have one of them.
    pub fn truncate(&mut self, count: usize) {
        for style in self.styles.drain(count.max(1)..) {
            self.ids.remove(to_json(&style).as_str());
        }
    }

    /// The number of what `shown` looks like after a change. `shown` is what the cell
    /// shows, also when that is the format of its row or column.
    pub fn changed(&mut self, shown: StyleId, change: &Style) -> StyleId {
        let format = self.get(shown).unwrap_or_else(|| self.plain());
        self.add(format.with(change))
    }
}

#[cfg(test)]
mod tests;
