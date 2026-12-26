//! Typed columns own payload buffers; batches add an optional flat row selection.

use std::cmp::Ordering;
use std::fmt::Write;

use sheetwrite_base::{is_same_name, name_key};
use sheetwrite_document::address::ColumnId;
use sheetwrite_document::query::{QueryColumn, QueryColumnType};

use crate::budget::OutputBudget;
use crate::buffers::{at, flat_index, row_index, Bits, Texts};
use crate::limits::{Diagnostic, Limits};
use crate::mixed::Mixed;
use crate::name_index::NameIndex;

mod parts;
pub use parts::ColumnParts;
pub use parts::ColumnValues;
pub use parts::MixedParts;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    /// An empty cell.
    Null,
    /// A cell error, named by its stable code such as `conversion`.
    Error(&'a str),
    Number(f64),
    Logical(bool),
    Text(&'a str),
    /// Whole days since 1970-01-01.
    Date(i32),
    /// Microseconds since 1970-01-01T00:00:00.
    DateTime(i64),
}

impl Value<'_> {
    #[must_use]
    pub const fn column_type(self) -> Option<QueryColumnType> {
        match self {
            Self::Null | Self::Error(_) => None,
            Self::Number(_) => Some(QueryColumnType::Number),
            Self::Logical(_) => Some(QueryColumnType::Logical),
            Self::Text(_) => Some(QueryColumnType::Text),
            Self::Date(_) => Some(QueryColumnType::Date),
            Self::DateTime(_) => Some(QueryColumnType::DateTime),
        }
    }
}

#[derive(Debug)]
enum Payload {
    Numbers(Vec<f64>),
    Logical(Bits),
    Texts(Texts),
    Dates(Vec<i32>),
    DateTimes(Vec<i64>),
    Mixed(Mixed),
}

#[derive(Debug)]
pub struct Column {
    pub(crate) spec: QueryColumn,
    payload: Payload,
    valid: Bits,
    errors: Bits,
    error_records: Vec<(u32, u32)>,
    error_codes: Vec<String>,
}

impl Column {
    #[must_use]
    pub fn new(spec: QueryColumn) -> Self {
        let payload = match spec.column_type {
            QueryColumnType::Number => Payload::Numbers(Vec::new()),
            QueryColumnType::Logical => Payload::Logical(Bits::default()),
            QueryColumnType::Text => Payload::Texts(Texts::default()),
            QueryColumnType::Date => Payload::Dates(Vec::new()),
            QueryColumnType::DateTime => Payload::DateTimes(Vec::new()),
            QueryColumnType::Mixed => Payload::Mixed(Mixed::default()),
        };
        Self {
            spec,
            payload,
            valid: Bits::default(),
            errors: Bits::default(),
            error_records: Vec::new(),
            error_codes: Vec::new(),
        }
    }

    /// The identity that steps use: renaming never changes it.
    #[must_use]
    pub const fn id(&self) -> &ColumnId {
        &self.spec.id
    }

    #[must_use]
    pub const fn name(&self) -> &str {
        self.spec.name.as_str()
    }

    #[must_use]
    pub const fn column_type(&self) -> QueryColumnType {
        self.spec.column_type
    }

    /// Physical row count, before any batch-level selection.
    pub(crate) const fn len(&self) -> usize {
        self.valid.len()
    }

    pub fn push(&mut self, value: Value<'_>) -> Result<(), Diagnostic> {
        let row = flat_index(self.len())?;
        if row == u32::MAX {
            return Err(Diagnostic::limit());
        }

        if value.column_type().is_some_and(|kind| {
            self.column_type() != QueryColumnType::Mixed && kind != self.column_type()
        }) {
            return Err(Diagnostic::new("type"));
        }

        let stored = if matches!(value, Value::Number(number) if !number.is_finite()) {
            Value::Error("conversion")
        } else {
            value
        };

        let error_index = if let Value::Error(code) = stored {
            let index = self.intern_error(code)?;
            Some(index)
        } else {
            None
        };

        match &mut self.payload {
            Payload::Numbers(values) => values.push(if let Value::Number(number) = stored {
                number
            } else {
                0.0
            }),
            Payload::Logical(values) => values.push(matches!(stored, Value::Logical(true)))?,
            Payload::Texts(values) => values.push(if let Value::Text(text) = stored {
                text
            } else {
                ""
            })?,
            Payload::Dates(values) => values.push(if let Value::Date(days) = stored {
                days
            } else {
                0
            }),
            Payload::DateTimes(values) => values.push(if let Value::DateTime(micros) = stored {
                micros
            } else {
                0
            }),
            Payload::Mixed(values) => values.push(stored, error_index)?,
        }

        if let Some(code) = error_index {
            self.error_records.push((row, code));
        }

        self.valid
            .push(!matches!(stored, Value::Null | Value::Error(_)))?;
        self.errors.push(matches!(stored, Value::Error(_)))?;

        Ok(())
    }

    pub fn value(&self, row: usize) -> Result<Value<'_>, Diagnostic> {
        if let Payload::Mixed(values) = &self.payload {
            return values.get(row, &self.error_codes);
        }

        if self.errors.get(row)? {
            return Ok(Value::Error(self.error_code(row)?));
        }

        if !self.valid.get(row)? {
            return Ok(Value::Null);
        }

        Ok(match &self.payload {
            Payload::Numbers(values) => Value::Number(*at(values, row)?),
            Payload::Logical(values) => Value::Logical(values.get(row)?),
            Payload::Texts(values) => Value::Text(values.get(row)?),
            Payload::Dates(values) => Value::Date(*at(values, row)?),
            Payload::DateTimes(values) => Value::DateTime(*at(values, row)?),
            Payload::Mixed(values) => values.get(row, &self.error_codes)?,
        })
    }

    fn error_code(&self, row: usize) -> Result<&str, Diagnostic> {
        let flat_row = flat_index(row)?;
        let index = self
            .error_records
            .binary_search_by_key(&flat_row, |record| record.0)
            .ok()
            .ok_or_else(|| Diagnostic::new("error-code"))?;
        let code = row_index(at(&self.error_records, index)?.1)?;

        Ok(at(&self.error_codes, code)?.as_str())
    }

    fn intern_error(&mut self, code: &str) -> Result<u32, Diagnostic> {
        if let Some(index) = self.error_codes.iter().position(|prior| prior == code) {
            return flat_index(index);
        }

        let index = flat_index(self.error_codes.len())?;
        self.error_codes.push(code.to_owned());
        Ok(index)
    }
}

/// Columns have equal physical lengths; selection entries are checked physical row ids.
#[derive(Debug, Default)]
pub struct Batch {
    pub(crate) columns: Vec<Column>,
    pub(crate) rows: usize,
    pub(crate) selection: Option<Vec<u32>>,
}

impl Batch {
    pub fn new(columns: Vec<Column>, rows: usize, limits: &Limits) -> Result<Self, Diagnostic> {
        limits.shape(rows, columns.len())?;
        if columns.iter().any(|column| column.len() != rows) {
            return Err(Diagnostic::new("shape"));
        }

        validate_names(&columns)?;
        Ok(Self {
            columns,
            rows,
            selection: None,
        })
    }

    pub fn row_count(&self) -> usize {
        self.selection.as_ref().map_or(self.rows, Vec::len)
    }

    /// Ordered physical columns; use `value` to apply the logical row selection.
    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// The columns of a batch without a row selection, which is what a run gives.
    #[must_use]
    pub fn into_columns(self) -> Vec<Column> {
        debug_assert!(self.selection.is_none(), "a run applies its selection");
        self.columns
    }

    pub fn value(&self, column: usize, row: usize) -> Result<Value<'_>, Diagnostic> {
        let physical = if let Some(rows) = &self.selection {
            row_index(*at(rows, row)?)?
        } else {
            row
        };

        at(&self.columns, column)?.value(physical)
    }

    pub fn column_index(&self, id: &ColumnId) -> Result<usize, Diagnostic> {
        self.columns
            .iter()
            .position(|column| column.id() == id)
            .ok_or_else(|| Diagnostic::column(id.as_str()))
    }

    /// Returned views obey the byte ceiling even when no step had to allocate new columns.
    pub(crate) fn validate_budget(&self, limits: &Limits) -> Result<(), Diagnostic> {
        let mut budget = OutputBudget::new(limits);
        for (index, column) in self.columns.iter().enumerate() {
            for row in 0..self.row_count() {
                budget.admit(column.column_type(), self.value(index, row)?)?;
            }
        }

        Ok(())
    }

    pub fn materialize(self, limits: &Limits) -> Result<Self, Diagnostic> {
        if self.selection.is_none() {
            return Ok(self);
        }

        let mut columns: Vec<Column> = self
            .columns
            .iter()
            .map(|column| Column::new(column.spec.clone()))
            .collect();
        let mut budget = OutputBudget::new(limits);
        for (index, column) in columns.iter_mut().enumerate() {
            for row in 0..self.row_count() {
                budget.push(column, self.value(index, row)?)?;
            }
        }

        Self::new(columns, self.row_count(), limits)
    }
}

/// The columns may become a table, so no two have one id, and no two have one name by the rule
/// of table headers. A name of spaces alone is refused too. This holds even without rows.
pub(crate) fn validate_names(columns: &[Column]) -> Result<(), Diagnostic> {
    let ids: Vec<&str> = columns.iter().map(|column| column.id().as_str()).collect();
    let keys: Vec<String> = columns
        .iter()
        .map(|column| name_key(column.name()))
        .collect();
    let names: Vec<&str> = keys.iter().map(String::as_str).collect();

    let has_blank = names.iter().any(|name| name.trim().is_empty());
    if has_blank || NameIndex::new(&names).has_repeated() || NameIndex::new(&ids).has_repeated() {
        return Err(Diagnostic::new("duplicate-column"));
    }

    Ok(())
}

/// `validate_names` for valid columns of which only those at `renamed` have a new name.
pub(crate) fn validate_renamed(columns: &[Column], renamed: &[usize]) -> Result<(), Diagnostic> {
    // Above a few names, sorting once is less work than comparing each with every column.
    const PAIRWISE_COUNT_MAX: usize = 8;

    if renamed.len() > PAIRWISE_COUNT_MAX {
        return validate_names(columns);
    }

    for position in renamed {
        let name = at(columns, *position)?.name();
        let is_taken = columns
            .iter()
            .enumerate()
            .any(|(other, column)| other != *position && is_same_name(name, column.name()));
        if is_taken || name.trim().is_empty() {
            return Err(Diagnostic::new("duplicate-column"));
        }
    }

    Ok(())
}

/// Values of different types order as Excel's `List.Sort` orders them; text by UTF-16 units.
pub(crate) fn compare(left: Value<'_>, right: Value<'_>) -> Ordering {
    match (left, right) {
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        (Value::Number(left_number), Value::Number(right_number)) => {
            match left_number.partial_cmp(&right_number) {
                Some(order) => order,
                None => Ordering::Equal,
            }
        }
        (Value::Logical(left_logical), Value::Logical(right_logical)) => {
            left_logical.cmp(&right_logical)
        }
        (Value::Text(left_text), Value::Text(right_text)) => {
            left_text.encode_utf16().cmp(right_text.encode_utf16())
        }
        (Value::Date(left_days), Value::Date(right_days)) => left_days.cmp(&right_days),
        (Value::DateTime(left_micros), Value::DateTime(right_micros)) => {
            left_micros.cmp(&right_micros)
        }
        _ => type_rank(left).cmp(&type_rank(right)),
    }
}

const fn type_rank(value: Value<'_>) -> u8 {
    match value {
        Value::Null => 0,
        Value::Error(_) => 1,
        Value::Date(_) => 2,
        Value::DateTime(_) => 3,
        Value::Number(_) => 4,
        Value::Logical(_) => 5,
        Value::Text(_) => 6,
    }
}

/// Display is the shortest decimal text that reads back to the same f64, with
/// no exponent. The engine and the M writer share this one out-of-line copy,
/// so the float formatter is linked once.
#[inline(never)]
pub(crate) fn number_text_family(out: &mut String, value: f64) {
    _ = write!(out, "{value}");
}

/// The same in every language, so a refresh gives everybody the same text.
pub(crate) fn formatted(value: Value<'_>) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.to_owned()),
        Value::Number(number) => {
            let mut text = String::new();
            number_text_family(&mut text, number);
            Some(text)
        }
        Value::Logical(logical) => Some(logical.to_string()),
        Value::Date(days) => crate::calendar::format_date(days),
        Value::DateTime(micros) => crate::calendar::format_datetime(micros),
        Value::Null | Value::Error(_) => None,
    }
}
