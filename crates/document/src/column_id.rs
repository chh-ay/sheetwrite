use crate::record::checked_text;
use crate::sheet_object_id::is_within;

/// As long as Excel's longest column name.
const NAME_UNITS_MAX: usize = 255;

checked_text! {
    /// The id of a column in its table or query. A stored column's id is the
    /// name Excel gave it, so any text is allowed, also one that ends in a space.
    ColumnId: is_a_name
}

checked_text! {
    ColumnName: is_a_name
}

pub(crate) fn is_a_name(text: &str) -> bool {
    !text.is_empty() && is_within(text, NAME_UNITS_MAX)
}
