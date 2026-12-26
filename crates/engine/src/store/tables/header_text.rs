use std::borrow::Cow;

use sheetwrite_document::BlockCell;

use crate::eval::{boolean_text, text_from_value};
use crate::types::Value;

/// The text that a value becomes in a header cell, the same in every language and number
/// format. `None` for a cell without a value of its own.
pub(in crate::store) fn header_text(cell: BlockCell<'_>) -> Option<Cow<'_, str>> {
    match cell {
        BlockCell::Text(text) => Some(Cow::Borrowed(text)),
        BlockCell::Number(number) => {
            let value = Value::Number(number);
            let text = text_from_value(&value).ok()?;
            Some(Cow::Owned(text.into_owned()))
        }
        BlockCell::Bool(is_true) => Some(Cow::Borrowed(boolean_text(is_true))),
        BlockCell::Error(error) => Some(Cow::Borrowed(error.shown_text())),
        BlockCell::Blank | BlockCell::Formula(_) | BlockCell::NotLoaded => None,
    }
}
