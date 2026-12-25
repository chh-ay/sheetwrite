//! Where the rows of a pivot come from, and what its fields are called.

use std::borrow::Cow;

use super::grouping::{automatic_date_parts, FieldGroup};
use crate::float_text::NumberText;
use crate::types::Value;

// The field list shows the one type of every nonblank value of a field, blank for an empty field,
// or mixed.
const FIELD_BLANK: u8 = 0;
const FIELD_NUMBER: u8 = 1;
const FIELD_TEXT: u8 = 2;
const FIELD_BOOL: u8 = 3;
const FIELD_MIXED: u8 = 4;

pub(crate) trait PivotSource {
    fn rows(&self) -> usize;
    fn width(&self) -> usize;
    fn header(&self, field: usize) -> Value;
    fn value(&self, row: usize, field: usize) -> Value;
}

/// A grouped field's item shows its text (`Jan`, `0-9`), any other key as it is. Grouped field `g`
/// is field `source_width + g`.
pub(super) fn item_label(
    groups: &[FieldGroup],
    source_width: usize,
    field: usize,
    key: Value,
) -> Value {
    match field
        .checked_sub(source_width)
        .and_then(|index| groups.get(index))
    {
        Some(group) => group.label(&key),
        None => key,
    }
}

/// ASCII text compares without allocation.
pub(super) fn same_name(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() {
        left.eq_ignore_ascii_case(right)
    } else {
        left.to_lowercase() == right.to_lowercase()
    }
}

/// This is [`field_name`], borrowing a text header instead of copying it.
pub(super) fn field_name_ref(header: &Value, field: usize) -> Cow<'_, str> {
    if let Value::Text(text) = header {
        if !text.is_empty() {
            return Cow::Borrowed(text);
        }
    }
    Cow::Owned(field_name(header, field))
}

/// A blank header gives `ColumnN`.
pub(crate) fn field_name(header: &Value, field: usize) -> String {
    match header {
        Value::Text(text) if !text.is_empty() => text.to_string(),
        Value::Number(number) => NumberText::of(*number).as_str().to_owned(),
        Value::Bool(true) => "TRUE".into(),
        Value::Bool(false) => "FALSE".into(),
        Value::Text(_) | Value::Blank | Value::Error(_) => format!("Column{}", field + 1),
    }
}

/// The field list shows each field's name and type, and the date parts Excel's automatic grouping
/// gives it as a date field (bit `n` for [`crate::pivot::grouping::DatePart`] code `n`; 0 for a
/// field that holds anything but numbers).
pub(crate) struct SourceFields {
    pub(crate) names: Vec<String>,
    pub(crate) types: Vec<u8>,
    pub(crate) date_groups: Vec<u8>,
}

pub(crate) fn source_fields(source: &impl PivotSource) -> SourceFields {
    let width = source.width();
    let names = (0..width)
        .map(|field| field_name(&source.header(field), field))
        .collect();
    let (types, date_groups) = (0..width).map(|field| field_type(source, field)).unzip();
    SourceFields {
        names,
        types,
        date_groups,
    }
}

/// Gives the one type of every nonblank value, blank for an empty field, or mixed; and for a number
/// field, the bits of the date parts [`automatic_date_parts`] gives its smallest and largest
/// number.
fn field_type(source: &impl PivotSource, field: usize) -> (u8, u8) {
    let mut seen = FIELD_BLANK;
    let (mut smallest, mut largest) = (f64::INFINITY, f64::NEG_INFINITY);
    for row in 0..source.rows() {
        let kind = match source.value(row, field) {
            Value::Number(number) => {
                smallest = smallest.min(number);
                largest = largest.max(number);
                FIELD_NUMBER
            }
            Value::Text(text) if !text.is_empty() => FIELD_TEXT,
            Value::Bool(_) => FIELD_BOOL,
            Value::Text(_) | Value::Blank | Value::Error(_) => continue,
        };
        if seen != FIELD_BLANK && seen != kind {
            return (FIELD_MIXED, 0);
        }
        seen = kind;
    }

    if seen != FIELD_NUMBER {
        return (seen, 0);
    }

    let parts = automatic_date_parts(smallest, largest);
    let bits = parts.iter().fold(0, |bits, part| bits | 1 << part.code());
    (seen, bits)
}
