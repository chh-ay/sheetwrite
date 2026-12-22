use sheetwrite_base::{Area, Axis, Col, LineShift};

use crate::filter::FilterColor;
use crate::record::{checked_list, checked_text, one_of, record};
use crate::text_rules::is_within;

/// As many levels as Excel's Sort dialog has.
pub(crate) const KEYS_MAX: usize = 64;

/// Excel keeps a custom list in one text of this length.
const LIST_ENTRIES_MAX: usize = 255;

checked_list! {
    /// The first key decides, the next ones order what it leaves equal.
    #[derive(Default)]
    SortKeys of SortKey, up to KEYS_MAX, if are_different
}

record! {
    SortKey {
        column: Col = "column",
        by: SortBy = "by",
        /// Largest first, or the cells with the colour last.
        is_descending: bool = "isDescending",
    }
}

one_of! {
    SortBy {
        Value(ValueOrder) = "value",
        FillColor(FilterColor) = "fillColor",
        FontColor(FilterColor) = "fontColor",
    }
}

record! {
    ValueOrder {
        /// Its entries come first, in this order, whatever their case.
        custom_list: Option<CustomList> = "customList",
        is_case_sensitive: bool = "isCaseSensitive",
    }
}

checked_list! {
    CustomList of ListEntry, up to LIST_ENTRIES_MAX, if has_entries
}

const fn has_entries(entries: &[ListEntry]) -> bool {
    !entries.is_empty()
}

checked_text! {
    ListEntry: is_list_entry
}

fn is_list_entry(text: &str) -> bool {
    !text.is_empty() && is_within(text, 255)
}

/// Colours of one column can each have a key; values only one.
fn are_different(keys: &[SortKey]) -> bool {
    keys.iter().enumerate().all(|(index, key)| {
        keys[..index]
            .iter()
            .all(|before| (before.column, &before.by) != (key.column, &key.by))
    })
}

impl SortKeys {
    /// Without the keys of columns that are removed or leave `area`.
    pub(crate) fn after_shift(&self, shift: LineShift, area: Option<Area>) -> Self {
        let keys = self.as_slice().iter().filter_map(|key| {
            Some(SortKey {
                column: column_after_shift(key.column, shift, area)?,
                ..key.clone()
            })
        });

        Self(keys.collect())
    }
}

/// `None` for a column that is removed or leaves `area`. Without an `area` it can
/// go anywhere on its sheet.
pub(crate) fn column_after_shift(column: Col, shift: LineShift, area: Option<Area>) -> Option<Col> {
    let index = shift.carry_line(column.index())?;
    let is_inside = area.is_none_or(|own_area| {
        let columns = own_area.lines(Axis::Column);
        columns.first() <= index && index <= columns.last()
    });

    is_inside.then(|| Col::new(index)).flatten()
}

/// Moved columns can change places, so each one finds its own.
pub(crate) fn insert_by_column<T>(items: &mut Vec<T>, item: T, column_of: impl Fn(&T) -> Col) {
    let place = items.partition_point(|before| column_of(before) < column_of(&item));
    items.insert(place, item);
}
