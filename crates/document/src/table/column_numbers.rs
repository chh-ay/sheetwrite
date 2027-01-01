//! A new column gets a number that no column of its table ever had. Others name columns by their
//! ids: with the id of a removed one, a person's own column would be taken for one that a query
//! wrote, and the next refresh would overwrite it.

use sheetwrite_base::number_conversion::u32_from_usize;

use super::Table;

impl Table {
    /// New columns are numbered from the one after it.
    pub(super) fn last_number(&self) -> u32 {
        let count = u32_from_usize(self.columns.as_slice().len());
        self.highest_number()
            .map_or(count, |highest| highest.max(count))
    }

    /// This table, which takes the place of `before`, with the highest number of both. So it never
    /// goes down, whoever made the change and also in an undo. `None` if it's right already.
    pub(crate) fn with_numbers_of(&self, before: Option<&Self>) -> Option<Self> {
        let highest = self
            .highest_number()
            .max(before.and_then(Self::highest_number));
        let last_removed_number = highest.filter(|_| highest > self.highest_number_there());

        (last_removed_number != self.last_removed_number).then(|| Self {
            last_removed_number,
            ..self.clone()
        })
    }

    /// Whether only the numbers that they remember are different, if anything is.
    pub(crate) fn is_same_but_for_numbers(&self, other: &Self) -> bool {
        self.columns == other.columns
            && *self
                == Self {
                    last_removed_number: self.last_removed_number,
                    ..other.clone()
                }
    }

    fn highest_number(&self) -> Option<u32> {
        self.highest_number_there().max(self.last_removed_number)
    }

    fn highest_number_there(&self) -> Option<u32> {
        let columns = self.columns.as_slice().iter();
        columns.filter_map(|column| column.id.number()).max()
    }
}
