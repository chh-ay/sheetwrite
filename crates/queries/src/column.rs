//! Typed columns own payload buffers; batches add an optional flat row selection.

use crate::budget::OutputBudget;
use crate::buffers::{at, flat_index, row_index, Bits, Texts};
use crate::mixed::Mixed;
use crate::name_key::{compare_upper, nfc, same_upper, sorted_positions, NameIndex};
use crate::plan::{ColumnSpec, ColumnType, Diagnostic, Limits};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt::Write;

mod transfer;
pub(crate) use transfer::ColumnBuffers;

/// A borrowed scalar view; null and error remain distinct from every typed value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    /// An empty cell.
    Null,
    /// A cell error, named by its stable code such as `conversion`.
    Error(&'a str),
    /// A finite number.
    Number(f64),
    Logical(bool),
    Text(&'a str),
    /// Whole days since 1970-01-01.
    Date(i32),
    /// Microseconds since 1970-01-01T00:00:00.
    DateTime(i64),
}

impl Value<'_> {
    /// The column type that holds this value, or `None` for a null or an error, which fit a
    /// column of any type.
    #[must_use]
    pub const fn column_type(self) -> Option<ColumnType> {
        match self {
            Self::Null | Self::Error(_) => None,
            Self::Number(_) => Some(ColumnType::Number),
            Self::Logical(_) => Some(ColumnType::Logical),
            Self::Text(_) => Some(ColumnType::Text),
            Self::Date(_) => Some(ColumnType::Date),
            Self::DateTime(_) => Some(ColumnType::DateTime),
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

/// One typed payload with row validity, error bits, and an interned error-code pool.
#[derive(Debug)]
pub struct Column {
    pub(crate) spec: ColumnSpec,
    payload: Payload,
    valid: Bits,
    errors: Bits,
    error_records: Vec<(u32, u32)>,
    error_codes: Vec<String>,
}

impl Column {
    /// Creates an empty column; appended values must match its declared type.
    #[must_use]
    pub fn new(spec: ColumnSpec) -> Self {
        let payload = match spec.column_type {
            ColumnType::Number => Payload::Numbers(Vec::new()),
            ColumnType::Logical => Payload::Logical(Bits::default()),
            ColumnType::Text => Payload::Texts(Texts::default()),
            ColumnType::Date => Payload::Dates(Vec::new()),
            ColumnType::DateTime => Payload::DateTimes(Vec::new()),
            ColumnType::Mixed => Payload::Mixed(Mixed::default()),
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

    /// Stable identity used by plans; rename never changes it.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.spec.id
    }

    /// Display name used by source fields and exported table headers.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.spec.name
    }

    /// The fixed payload type; mixed columns carry their own lane tags.
    #[must_use]
    pub const fn column_type(&self) -> ColumnType {
        self.spec.column_type
    }

    /// Physical row count, before any batch-level selection.
    pub(crate) const fn len(&self) -> usize {
        self.valid.len()
    }

    /// Appends a typed value; non-finite numbers become conversion errors.
    pub fn push(&mut self, value: Value<'_>) -> Result<(), Diagnostic> {
        let row = flat_index(self.len())?;
        if row == u32::MAX {
            return Err(Diagnostic::limit());
        }

        if value.column_type().is_some_and(|kind| {
            self.column_type() != ColumnType::Mixed && kind != self.column_type()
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

    /// Reads a physical row; invalid row or lane indexes return a diagnostic.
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
    /// Validates shape, identities and names before a batch enters the engine.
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

    /// Logical row count after all filters, without copying the payload lanes.
    pub fn row_count(&self) -> usize {
        self.selection.as_ref().map_or(self.rows, Vec::len)
    }

    /// Ordered physical columns; use `value` to apply the logical row selection.
    #[must_use]
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Reads a logical cell without panicking on caller-provided coordinates.
    pub fn value(&self, column: usize, row: usize) -> Result<Value<'_>, Diagnostic> {
        let physical = if let Some(rows) = &self.selection {
            row_index(*at(rows, row)?)?
        } else {
            row
        };

        at(&self.columns, column)?.value(physical)
    }

    /// The index of the column whose stable identity is `id`, or a `column` diagnostic.
    pub fn column_index(&self, id: &str) -> Result<usize, Diagnostic> {
        self.columns
            .iter()
            .position(|column| column.id() == id)
            .ok_or_else(|| Diagnostic::column(id))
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

    /// Copies a selected view only when the caller needs owned contiguous columns.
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

/// Every column needs a non-empty identity and a non-blank name. Identities must be unique,
/// and names must be unique as table headers require: compared in NFC with letter case ignored
/// in every alphabet, as core's `workbookTableNameKey` compares them. This holds even when the
/// batch has no rows.
pub(crate) fn validate_names(columns: &[Column]) -> Result<(), Diagnostic> {
    let ids: Vec<&str> = columns.iter().map(Column::id).collect();
    let names: Vec<Cow<'_, str>> = columns.iter().map(|column| nfc(column.name())).collect();
    let compare = |left: usize, right: usize| match (names.get(left), names.get(right)) {
        (Some(left_name), Some(right_name)) => compare_upper(left_name, right_name),
        (left_name, right_name) => left_name.is_some().cmp(&right_name.is_some()),
    };

    let has_blank =
        ids.iter().any(|id| id.is_empty()) || names.iter().any(|name| name.trim().is_empty());
    let has_repeated_name = sorted_positions(names.len(), &compare)
        .windows(2)
        .any(|pair| matches!(pair, [left, right] if compare(*left, *right).is_eq()));
    if has_blank || has_repeated_name || NameIndex::new(&ids).has_repeated() {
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
        let name = nfc(at(columns, *position)?.name());
        let is_taken = columns
            .iter()
            .enumerate()
            .any(|(other, column)| other != *position && same_upper(&name, &nfc(column.name())));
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
/// so the float formatter is linked once. `#[inline(never)]` and the
/// `--no-inline=*_family` wasm-opt flag in Cargo.toml keep it out of line.
#[inline(never)]
pub(crate) fn number_text_family(out: &mut String, value: f64) {
    // Writing to a String cannot fail.
    _ = write!(out, "{value}");
}

/// Formatting is invariant so refresh does not depend on the host's locale.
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
