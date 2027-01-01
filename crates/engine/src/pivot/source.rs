//! Where the rows of a pivot come from, and what its fields are called.

use std::borrow::Cow;

use super::grouping::{automatic_date_parts, DatePart, FieldGroup};
use crate::float_text::NumberText;
use crate::types::Value;

/// What all values of a column are. Blank ones and errors don't count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PivotColumnKind {
    /// It has no values.
    Blank = 0,
    Number = 1,
    Text = 2,
    Bool = 3,
    Mixed = 4,
}

pub(crate) trait PivotSource {
    fn rows(&self) -> usize;
    /// The rows from here on have no values yet, and [`Self::value`] is blank for them.
    fn rows_with_values(&self) -> usize {
        self.rows()
    }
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

pub(crate) struct SourceField {
    pub(crate) name: String,
    pub(crate) kind: PivotColumnKind,
    /// How Excel groups the column by itself if its numbers are dates. Empty for other columns.
    pub(crate) date_parts: &'static [DatePart],
}

/// Reads the whole source.
pub(crate) fn source_fields(source: &impl PivotSource) -> Vec<SourceField> {
    let fields = (0..source.width()).map(|field| {
        let (kind, date_parts) = kind_of(source, field);
        SourceField {
            name: field_name(&source.header(field), field),
            kind,
            date_parts,
        }
    });
    fields.collect()
}

fn kind_of(source: &impl PivotSource, field: usize) -> (PivotColumnKind, &'static [DatePart]) {
    let mut seen = PivotColumnKind::Blank;
    let (mut smallest, mut largest) = (f64::INFINITY, f64::NEG_INFINITY);
    for row in 0..source.rows() {
        let kind = match source.value(row, field) {
            Value::Number(number) => {
                smallest = smallest.min(number);
                largest = largest.max(number);
                PivotColumnKind::Number
            }
            Value::Text(text) if !text.is_empty() => PivotColumnKind::Text,
            Value::Bool(_) => PivotColumnKind::Bool,
            Value::Text(_) | Value::Blank | Value::Error(_) => continue,
        };
        if seen != PivotColumnKind::Blank && seen != kind {
            return (PivotColumnKind::Mixed, &[]);
        }
        seen = kind;
    }

    if seen != PivotColumnKind::Number {
        return (seen, &[]);
    }
    (seen, automatic_date_parts(smallest, largest))
}
