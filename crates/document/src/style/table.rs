//! The styles of a workbook. Each has one number, which cells, rows and columns hold.

use super::Style;
use crate::numbered_values::NumberedValues;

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

/// The formats that cells, rows and columns have.
#[derive(Clone, Debug)]
pub struct StyleTable {
    /// The first is that of [`StyleId::PLAIN`], which Excel calls "Normal".
    styles: NumberedValues<Style>,
    plain: Style,
}

impl Default for StyleTable {
    fn default() -> Self {
        let mut styles = NumberedValues::default();
        styles.number_of(Style::default());
        Self {
            styles,
            plain: Style::default(),
        }
    }
}

impl StyleTable {
    /// What a cell looks like when neither it nor its row or column has a format.
    #[must_use]
    pub const fn plain(&self) -> &Style {
        &self.plain
    }

    /// Changes the look of every plain cell. All other numbers keep their style.
    pub fn set_plain(&mut self, format: Style) {
        self.plain = format.as_whole_format();
        self.styles.replace(StyleId::PLAIN.0, self.plain.clone());
    }

    /// The number of a cell's whole format. It is never [`StyleId::NOT_LISTED`].
    pub fn add(&mut self, format: Style) -> StyleId {
        StyleId(self.styles.number_of(format.as_whole_format()))
    }

    /// `None` for [`StyleId::NOT_LISTED`] and for a number that this workbook hasn't
    /// given.
    #[must_use]
    pub fn get(&self, id: StyleId) -> Option<&Style> {
        self.styles.get(id.0)
    }

    /// In the order of their numbers, without the plain one. Added to an empty list in
    /// this order, each gets its number again.
    pub fn formats(&self) -> impl Iterator<Item = &Style> {
        self.styles.iter().skip(1)
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        self.styles.count()
    }

    /// Forgets those after the first `count`. No cell may have one of them.
    pub fn truncate(&mut self, count: usize) {
        self.styles.truncate(count.max(1));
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
