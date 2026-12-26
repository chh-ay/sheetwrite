use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnType;

use super::{Column, Payload, Value};
use crate::buffers::{at, row_index, Bits, TextParts, Texts};
use crate::limits::Diagnostic;
use crate::mixed::{Mixed, LOGICAL_TAG};

/// A column taken apart into its buffers, so that millions of values change hands without a
/// copy. Bits go eight to a byte, the lowest first.
#[derive(Debug)]
pub struct ColumnParts {
    pub column: QueryColumn,
    pub values: ColumnValues,
    /// A bit for each row: whether it has a value.
    pub valid: Vec<u8>,
    /// The rows with an error, from the first to the last, each with the place of its code in
    /// `error_codes`.
    pub errors: Vec<(u32, u32)>,
    pub error_codes: Vec<String>,
}

/// One value for each row. For a row without one, any value stands there.
#[derive(Debug)]
pub enum ColumnValues {
    Numbers(Vec<f64>),
    /// A bit for each row.
    Logical(Vec<u8>),
    Texts(TextParts),
    /// Whole days since 1970-01-01.
    Dates(Vec<i32>),
    /// Microseconds since 1970-01-01T00:00:00, without a time zone.
    DateTimes(Vec<i64>),
    Mixed(MixedParts),
}

/// The values of each type in a list of their own.
#[derive(Debug)]
pub struct MixedParts {
    /// For each row: 0 null, 1 number, 2 logical, 3 text, 4 date, 5 date and time, 6 error.
    pub tags: Vec<u8>,
    /// For each row, the place in the list of its type or in the column's error codes.
    pub indexes: Vec<u32>,
    pub numbers: Vec<f64>,
    pub logical: Vec<u8>,
    pub texts: TextParts,
    pub dates: Vec<i32>,
    pub date_times: Vec<i64>,
}

impl ColumnValues {
    /// The values of a column without rows.
    #[must_use]
    pub fn empty(column_type: QueryColumnType) -> Self {
        match column_type {
            QueryColumnType::Number => Self::Numbers(Vec::new()),
            QueryColumnType::Logical => Self::Logical(Vec::new()),
            QueryColumnType::Text => Self::Texts(TextParts::empty()),
            QueryColumnType::Date => Self::Dates(Vec::new()),
            QueryColumnType::DateTime => Self::DateTimes(Vec::new()),
            QueryColumnType::Mixed => Self::Mixed(MixedParts {
                tags: Vec::new(),
                indexes: Vec::new(),
                numbers: Vec::new(),
                logical: Vec::new(),
                texts: TextParts::empty(),
                dates: Vec::new(),
                date_times: Vec::new(),
            }),
        }
    }

    /// The numbers of a column of numbers, or of a mixed one. `None` for any other, as in the
    /// functions below.
    pub const fn numbers_mut(&mut self) -> Option<&mut Vec<f64>> {
        match self {
            Self::Numbers(numbers) => Some(numbers),
            Self::Mixed(mixed) => Some(&mut mixed.numbers),
            Self::Logical(_) | Self::Texts(_) | Self::Dates(_) | Self::DateTimes(_) => None,
        }
    }

    pub const fn logical_mut(&mut self) -> Option<&mut Vec<u8>> {
        match self {
            Self::Logical(bits) => Some(bits),
            Self::Mixed(mixed) => Some(&mut mixed.logical),
            Self::Numbers(_) | Self::Texts(_) | Self::Dates(_) | Self::DateTimes(_) => None,
        }
    }

    pub const fn texts_mut(&mut self) -> Option<&mut TextParts> {
        match self {
            Self::Texts(texts) => Some(texts),
            Self::Mixed(mixed) => Some(&mut mixed.texts),
            Self::Numbers(_) | Self::Logical(_) | Self::Dates(_) | Self::DateTimes(_) => None,
        }
    }

    pub const fn dates_mut(&mut self) -> Option<&mut Vec<i32>> {
        match self {
            Self::Dates(days) => Some(days),
            Self::Mixed(mixed) => Some(&mut mixed.dates),
            Self::Numbers(_) | Self::Logical(_) | Self::Texts(_) | Self::DateTimes(_) => None,
        }
    }

    pub const fn date_times_mut(&mut self) -> Option<&mut Vec<i64>> {
        match self {
            Self::DateTimes(micros) => Some(micros),
            Self::Mixed(mixed) => Some(&mut mixed.date_times),
            Self::Numbers(_) | Self::Logical(_) | Self::Texts(_) | Self::Dates(_) => None,
        }
    }

    pub const fn mixed_mut(&mut self) -> Option<&mut MixedParts> {
        match self {
            Self::Mixed(mixed) => Some(mixed),
            Self::Numbers(_)
            | Self::Logical(_)
            | Self::Texts(_)
            | Self::Dates(_)
            | Self::DateTimes(_) => None,
        }
    }
}

impl Column {
    #[must_use]
    pub fn into_parts(self) -> ColumnParts {
        let values = match self.payload {
            Payload::Numbers(values) => ColumnValues::Numbers(values),
            Payload::Logical(values) => ColumnValues::Logical(values.into_bytes()),
            Payload::Texts(values) => ColumnValues::Texts(values.into_parts()),
            Payload::Dates(values) => ColumnValues::Dates(values),
            Payload::DateTimes(values) => ColumnValues::DateTimes(values),
            Payload::Mixed(values) => ColumnValues::Mixed(MixedParts {
                tags: values.tags,
                indexes: values.indexes,
                numbers: values.numbers,
                logical: values.logical.into_bytes(),
                texts: values.texts.into_parts(),
                dates: values.dates,
                date_times: values.date_times,
            }),
        };

        ColumnParts {
            column: self.spec,
            values,
            valid: self.valid.into_bytes(),
            errors: self.error_records,
            error_codes: self.error_codes,
        }
    }

    /// Checks that the parts fit together for `rows` rows.
    pub fn from_parts(parts: ColumnParts, rows: usize) -> Result<Self, Diagnostic> {
        let valid = Bits::from_bytes(parts.valid, rows)?;
        let errors = error_mask(&parts.errors, &parts.error_codes, &valid, rows)?;
        let payload = payload(parts.values, parts.column.column_type, rows)?;
        let column = Self {
            spec: parts.column,
            payload,
            valid,
            errors,
            error_records: parts.errors,
            error_codes: parts.error_codes,
        };

        for row in 0..rows {
            column.check_row(row)?;
        }

        Ok(column)
    }

    /// A mixed column says twice whether a row has a value or an error, and which one.
    fn check_row(&self, row: usize) -> Result<(), Diagnostic> {
        let value = self.value(row)?;
        let is_error = matches!(value, Value::Error(_));
        let is_valid = !matches!(value, Value::Null | Value::Error(_));
        if is_error != self.errors.get(row)? || is_valid != self.valid.get(row)? {
            return Err(Diagnostic::new("shape"));
        }

        if is_error && value != Value::Error(self.error_code(row)?) {
            return Err(Diagnostic::new("shape"));
        }

        if matches!(value, Value::Number(number) if !number.is_finite()) {
            return Err(Diagnostic::new("non-finite"));
        }

        Ok(())
    }
}

fn error_mask(
    records: &[(u32, u32)],
    codes: &[String],
    valid: &Bits,
    rows: usize,
) -> Result<Bits, Diagnostic> {
    let mut previous = None;
    for (row, code) in records {
        let index = row_index(*row)?;
        if index >= rows || previous.is_some_and(|prior| prior >= *row) || valid.get(index)? {
            return Err(Diagnostic::new("shape"));
        }

        at(codes, row_index(*code)?)?;
        previous = Some(*row);
    }

    let mut errors = Bits::default();
    let mut pending = records.iter().peekable();
    for row in 0..rows {
        let has_error = pending
            .peek()
            .is_some_and(|record| row_index(record.0).ok() == Some(row));
        errors.push(has_error)?;
        if has_error {
            pending.next();
        }
    }

    Ok(errors)
}

fn payload(
    values: ColumnValues,
    column_type: QueryColumnType,
    rows: usize,
) -> Result<Payload, Diagnostic> {
    let (found_type, count, payload) = match values {
        ColumnValues::Numbers(numbers) => (
            QueryColumnType::Number,
            numbers.len(),
            Payload::Numbers(numbers),
        ),
        ColumnValues::Logical(bytes) => {
            let bits = Bits::from_bytes(bytes, rows)?;
            (QueryColumnType::Logical, bits.len(), Payload::Logical(bits))
        }
        ColumnValues::Texts(parts) => {
            let texts = Texts::from_parts(parts)?;
            (QueryColumnType::Text, texts.len(), Payload::Texts(texts))
        }
        ColumnValues::Dates(days) => (QueryColumnType::Date, days.len(), Payload::Dates(days)),
        ColumnValues::DateTimes(micros) => (
            QueryColumnType::DateTime,
            micros.len(),
            Payload::DateTimes(micros),
        ),
        ColumnValues::Mixed(parts) => {
            let count = parts.tags.len();
            (QueryColumnType::Mixed, count, Payload::Mixed(mixed(parts)?))
        }
    };

    if found_type != column_type {
        return Err(Diagnostic::new("type"));
    }
    if count != rows {
        return Err(Diagnostic::new("shape"));
    }

    Ok(payload)
}

fn mixed(parts: MixedParts) -> Result<Mixed, Diagnostic> {
    if parts.tags.len() != parts.indexes.len() {
        return Err(Diagnostic::new("shape"));
    }

    let is_logical = |tag: &u8| usize::from(*tag == LOGICAL_TAG);
    let logical_count = parts.tags.iter().map(is_logical).sum();
    Ok(Mixed {
        tags: parts.tags,
        indexes: parts.indexes,
        numbers: parts.numbers,
        logical: Bits::from_bytes(parts.logical, logical_count)?,
        texts: Texts::from_parts(parts.texts)?,
        dates: parts.dates,
        date_times: parts.date_times,
    })
}

#[cfg(test)]
mod tests;
