//! The styles of a workbook. Each has one number, which cells, rows and columns hold.

use std::rc::Rc;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};

use crate::style::Style;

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
    styles: Vec<Rc<Style>>,
    ids: FxHashMap<Rc<Style>, StyleId>,
}

impl Default for StyleTable {
    fn default() -> Self {
        let plain = Rc::new(Style::default());
        Self {
            styles: vec![Rc::clone(&plain)],
            ids: FxHashMap::from_iter([(plain, StyleId::PLAIN)]),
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
        let plain = Rc::new(format.as_whole_format());
        let before = std::mem::replace(&mut self.styles[0], Rc::clone(&plain));
        self.ids.remove(&before);
        self.ids.insert(plain, StyleId::PLAIN);
    }

    /// The number of a cell's whole format. It is never [`StyleId::NOT_LISTED`].
    pub fn add(&mut self, format: Style) -> StyleId {
        let whole = format.as_whole_format();
        if let Some(known) = self.ids.get(&whole) {
            return *known;
        }

        let style = Rc::new(whole);
        self.styles.push(Rc::clone(&style));
        let id = StyleId(u32_from_usize(self.styles.len()));
        self.ids.insert(style, id);
        id
    }

    /// `None` for [`StyleId::NOT_LISTED`] and for a number that this workbook hasn't
    /// given.
    #[must_use]
    pub fn get(&self, id: StyleId) -> Option<&Style> {
        let place = usize_from_u32(id.0).checked_sub(1)?;
        self.styles.get(place).map(Rc::as_ref)
    }

    /// In the order of their numbers, without the plain one. Added to an empty list in
    /// this order, each gets its number again.
    pub fn formats(&self) -> impl Iterator<Item = &Style> {
        self.styles.iter().skip(1).map(Rc::as_ref)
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
