use crate::record::checked_text;
use crate::table::ColumnNumber;
use crate::text_rules::is_within;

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

impl ColumnId {
    pub(crate) fn numbered(number: u32) -> Self {
        Self(format!("column-{number}").into_boxed_str())
    }

    /// `None` for an id that didn't come from [`Self::numbered`].
    pub(crate) fn number(&self) -> Option<ColumnNumber> {
        let number = self.as_str().strip_prefix("column-")?.parse().ok()?;
        ColumnNumber::new(number)
    }
}

pub(crate) fn is_a_name(text: &str) -> bool {
    !text.is_empty() && is_within(text, NAME_UNITS_MAX)
}
