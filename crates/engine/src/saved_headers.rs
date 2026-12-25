//! The columns of a saved table whose header cells show something else.

use std::borrow::Cow;

use crate::convert::usize_from_u32;
use crate::eval::text_from_value;
use crate::types::Value;

/// The names of all columns after what the header cells at `positions` hold. A cell with
/// a number has it in `numbers`, and the others have NaN there and their text in `texts`.
/// `None` when the lists don't fit together.
#[must_use]
pub fn names_from_headers(
    names: &[String],
    positions: &[u32],
    texts: &[String],
    numbers: &[f64],
) -> Option<Vec<String>> {
    if texts.len() != positions.len() || numbers.len() != positions.len() {
        return None;
    }

    let shown: Vec<_> = texts
        .iter()
        .zip(numbers)
        .map(|(text, &number)| {
            let value = Value::Number(number);
            let of_number = text_from_value(&value).ok();
            of_number.map_or(Cow::Borrowed(text.as_str()), |own| {
                Cow::Owned(own.into_owned())
            })
        })
        .collect();
    let typed: Vec<_> = positions
        .iter()
        .zip(&shown)
        .map(|(&position, text)| (usize_from_u32(position), &**text))
        .collect();

    let after = sheetwrite_document::names_from_headers(names, &typed)?;
    Some(after.iter().map(|name| name.as_str().to_owned()).collect())
}
