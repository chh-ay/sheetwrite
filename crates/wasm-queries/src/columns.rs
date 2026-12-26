//! Columns come from JavaScript and go back buffer by buffer. Each buffer moves once: a second
//! `take…` gives an empty one.

use std::mem;

use sheetwrite_document::address::{ColumnId, ColumnName};
use sheetwrite_document::query::{QueryColumn as Column, QueryColumnType};
use sheetwrite_queries::{ColumnParts, ColumnValues, Diagnostic, MixedParts, TextParts};
use wasm_bindgen::prelude::*;

use crate::thrown;

/// The codes of the column types; those of a mixed column's rows are the same from 1 to 5.
const TYPES: [(u8, QueryColumnType); 6] = [
    (1, QueryColumnType::Number),
    (2, QueryColumnType::Logical),
    (3, QueryColumnType::Text),
    (4, QueryColumnType::Date),
    (5, QueryColumnType::DateTime),
    (7, QueryColumnType::Mixed),
];

/// The values of a column. Only those of its type are filled, or all of them for a mixed one.
#[derive(Debug, Default)]
struct Buffers {
    numbers: Vec<f64>,
    logical: Vec<u8>,
    text: Vec<u8>,
    offsets: Vec<u32>,
    dates: Vec<i32>,
    date_times: Vec<i64>,
    tags: Vec<u8>,
    indexes: Vec<u32>,
}

impl Buffers {
    fn into_values(self, column_type: QueryColumnType) -> ColumnValues {
        let texts = TextParts {
            bytes: self.text,
            offsets: self.offsets,
        };

        match column_type {
            QueryColumnType::Number => ColumnValues::Numbers(self.numbers),
            QueryColumnType::Logical => ColumnValues::Logical(self.logical),
            QueryColumnType::Text => ColumnValues::Texts(texts),
            QueryColumnType::Date => ColumnValues::Dates(self.dates),
            QueryColumnType::DateTime => ColumnValues::DateTimes(self.date_times),
            QueryColumnType::Mixed => ColumnValues::Mixed(MixedParts {
                tags: self.tags,
                indexes: self.indexes,
                numbers: self.numbers,
                logical: self.logical,
                texts,
                dates: self.dates,
                date_times: self.date_times,
            }),
        }
    }

    fn from_values(values: ColumnValues) -> Self {
        let mut buffers = Self::default();
        match values {
            ColumnValues::Numbers(numbers) => buffers.numbers = numbers,
            ColumnValues::Logical(bits) => buffers.logical = bits,
            ColumnValues::Texts(texts) => {
                buffers.text = texts.bytes;
                buffers.offsets = texts.offsets;
            }
            ColumnValues::Dates(days) => buffers.dates = days,
            ColumnValues::DateTimes(micros) => buffers.date_times = micros,
            ColumnValues::Mixed(mixed) => {
                buffers = Self {
                    numbers: mixed.numbers,
                    logical: mixed.logical,
                    text: mixed.texts.bytes,
                    offsets: mixed.texts.offsets,
                    dates: mixed.dates,
                    date_times: mixed.date_times,
                    tags: mixed.tags,
                    indexes: mixed.indexes,
                }
            }
        }

        buffers
    }
}

/// One column on its way in. `QueryBatch.addColumn` checks that everything fits together.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ColumnBuilder {
    column: Column,
    valid: Vec<u8>,
    errors: Vec<(u32, u32)>,
    error_codes: Vec<String>,
    buffers: Buffers,
}

#[wasm_bindgen]
impl ColumnBuilder {
    #[wasm_bindgen(constructor)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes each buffer as its own argument"
    )]
    pub fn new(
        kind: u8,
        id: &str,
        name: &str,
        error_pool: Vec<String>,
        validity: Vec<u8>,
        error_rows: Vec<u32>,
        error_codes: &[u32],
    ) -> Result<Self, JsValue> {
        let Some(&(_, column_type)) = TYPES.iter().find(|(code, _)| *code == kind) else {
            return Err(thrown(Diagnostic::new("type")));
        };
        let names = ColumnId::new(id).zip(ColumnName::new(name));
        let Some((column_id, column_name)) = names else {
            return Err(thrown(Diagnostic::new("column-name")));
        };
        if error_rows.len() != error_codes.len() {
            return Err(thrown(Diagnostic::new("shape")));
        }

        Ok(Self {
            column: Column {
                id: column_id,
                name: column_name,
                column_type,
            },
            valid: validity,
            errors: error_rows
                .into_iter()
                .zip(error_codes.iter().copied())
                .collect(),
            error_codes: error_pool,
            buffers: Buffers::default(),
        })
    }

    #[wasm_bindgen(js_name = setNumbers)]
    pub fn set_numbers(&mut self, values: Vec<f64>) {
        self.buffers.numbers = values;
    }

    #[wasm_bindgen(js_name = setLogical)]
    pub fn set_logical(&mut self, values: Vec<u8>) {
        self.buffers.logical = values;
    }

    #[wasm_bindgen(js_name = setText)]
    pub fn set_text(&mut self, bytes: Vec<u8>, offsets: Vec<u32>) {
        self.buffers.text = bytes;
        self.buffers.offsets = offsets;
    }

    /// Whole days since 1970-01-01, not the serial numbers of a sheet.
    #[wasm_bindgen(js_name = setDates)]
    pub fn set_dates(&mut self, values: Vec<i32>) {
        self.buffers.dates = values;
    }

    /// Microseconds since 1970-01-01T00:00:00, without a time zone.
    #[wasm_bindgen(js_name = setDateTimes)]
    pub fn set_date_times(&mut self, values: Vec<i64>) {
        self.buffers.date_times = values;
    }

    /// For each row its type, and the place of its value in the buffer of that type.
    #[wasm_bindgen(js_name = setMixed)]
    pub fn set_mixed(&mut self, tags: Vec<u8>, indexes: Vec<u32>) {
        self.buffers.tags = tags;
        self.buffers.indexes = indexes;
    }
}

impl ColumnBuilder {
    pub(crate) fn into_parts(self) -> ColumnParts {
        ColumnParts {
            values: self.buffers.into_values(self.column.column_type),
            column: self.column,
            valid: self.valid,
            errors: self.errors,
            error_codes: self.error_codes,
        }
    }
}

/// One column on its way out.
#[wasm_bindgen]
#[derive(Debug)]
pub struct QueryColumn {
    column: Column,
    valid: Vec<u8>,
    error_rows: Vec<u32>,
    error_codes: Vec<u32>,
    error_pool: Vec<String>,
    buffers: Buffers,
}

impl From<ColumnParts> for QueryColumn {
    fn from(parts: ColumnParts) -> Self {
        let (error_rows, error_codes) = parts.errors.into_iter().unzip();

        Self {
            column: parts.column,
            valid: parts.valid,
            error_rows,
            error_codes,
            error_pool: parts.error_codes,
            buffers: Buffers::from_values(parts.values),
        }
    }
}

#[wasm_bindgen]
impl QueryColumn {
    #[wasm_bindgen(getter, js_name = columnType)]
    #[must_use]
    pub fn column_type(&self) -> u8 {
        let own = self.column.column_type;
        let found = TYPES.iter().find(|(_, column_type)| *column_type == own);
        found.map_or(0, |(code, _)| *code)
    }

    #[wasm_bindgen(getter, js_name = id)]
    #[must_use]
    pub fn id(&self) -> String {
        self.column.id.as_str().to_owned()
    }

    #[wasm_bindgen(getter, js_name = name)]
    #[must_use]
    pub fn name(&self) -> String {
        self.column.name.as_str().to_owned()
    }

    #[wasm_bindgen(js_name = takeErrorPool)]
    pub fn take_error_pool(&mut self) -> Vec<String> {
        mem::take(&mut self.error_pool)
    }

    /// Bit i is set only when row i is neither null nor an error.
    #[wasm_bindgen(js_name = takeValidity)]
    pub fn take_validity(&mut self) -> Vec<u8> {
        mem::take(&mut self.valid)
    }

    #[wasm_bindgen(js_name = takeErrorRows)]
    pub fn take_error_rows(&mut self) -> Vec<u32> {
        mem::take(&mut self.error_rows)
    }

    /// For each error row, the place of its code in the error pool.
    #[wasm_bindgen(js_name = takeErrorCodes)]
    pub fn take_error_codes(&mut self) -> Vec<u32> {
        mem::take(&mut self.error_codes)
    }

    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Vec<f64> {
        mem::take(&mut self.buffers.numbers)
    }

    #[wasm_bindgen(js_name = takeLogical)]
    pub fn take_logical(&mut self) -> Vec<u8> {
        mem::take(&mut self.buffers.logical)
    }

    #[wasm_bindgen(js_name = takeText)]
    pub fn take_text(&mut self) -> Vec<u8> {
        mem::take(&mut self.buffers.text)
    }

    /// Where each text starts, and then the length of all of them.
    #[wasm_bindgen(js_name = takeOffsets)]
    pub fn take_offsets(&mut self) -> Vec<u32> {
        mem::take(&mut self.buffers.offsets)
    }

    #[wasm_bindgen(js_name = takeDates)]
    pub fn take_dates(&mut self) -> Vec<i32> {
        mem::take(&mut self.buffers.dates)
    }

    #[wasm_bindgen(js_name = takeDateTimes)]
    pub fn take_date_times(&mut self) -> Vec<i64> {
        mem::take(&mut self.buffers.date_times)
    }

    #[wasm_bindgen(js_name = takeTags)]
    pub fn take_tags(&mut self) -> Vec<u8> {
        mem::take(&mut self.buffers.tags)
    }

    #[wasm_bindgen(js_name = takeIndexes)]
    pub fn take_indexes(&mut self) -> Vec<u32> {
        mem::take(&mut self.buffers.indexes)
    }
}
