//! Columns come from JavaScript and go back buffer by buffer. Each buffer moves once: a second
//! `take…` gives an empty one. A buffer that the column's type doesn't have is an error.

use std::mem;

use sheetwrite_document::{ColumnId, ColumnName, QueryColumn as Column, QueryColumnType};
use sheetwrite_queries::{ColumnParts, ColumnValues, Diagnostic, MixedParts, TextParts};
use wasm_bindgen::prelude::*;

use crate::thrown;

/// The codes of the column types; those of a mixed column's rows are the same from 1 to 5.
const fn type_code(column_type: QueryColumnType) -> u8 {
    match column_type {
        QueryColumnType::Number => 1,
        QueryColumnType::Logical => 2,
        QueryColumnType::Text => 3,
        QueryColumnType::Date => 4,
        QueryColumnType::DateTime => 5,
        QueryColumnType::Mixed => 7,
    }
}

const TYPES: [QueryColumnType; 6] = [
    QueryColumnType::Number,
    QueryColumnType::Logical,
    QueryColumnType::Text,
    QueryColumnType::Date,
    QueryColumnType::DateTime,
    QueryColumnType::Mixed,
];

/// The buffer that a column has only for some types.
fn of_type<T>(buffer: Option<&mut T>) -> Result<&mut T, JsValue> {
    buffer.ok_or_else(|| thrown(Diagnostic::new("type")))
}

/// One column on its way in. `QueryBatch.addColumn` checks that everything fits together.
#[wasm_bindgen]
#[derive(Debug)]
pub struct ColumnBuilder {
    parts: ColumnParts,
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
        let Some(column_type) = TYPES.into_iter().find(|own| type_code(*own) == kind) else {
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
            parts: ColumnParts {
                column: Column {
                    id: column_id,
                    name: column_name,
                    column_type,
                },
                values: ColumnValues::empty(column_type),
                valid: validity,
                errors: error_rows
                    .into_iter()
                    .zip(error_codes.iter().copied())
                    .collect(),
                error_codes: error_pool,
            },
        })
    }

    #[wasm_bindgen(js_name = setNumbers)]
    pub fn set_numbers(&mut self, values: Vec<f64>) -> Result<(), JsValue> {
        *of_type(self.parts.values.numbers_mut())? = values;
        Ok(())
    }

    #[wasm_bindgen(js_name = setLogical)]
    pub fn set_logical(&mut self, values: Vec<u8>) -> Result<(), JsValue> {
        *of_type(self.parts.values.logical_mut())? = values;
        Ok(())
    }

    #[wasm_bindgen(js_name = setText)]
    pub fn set_text(&mut self, bytes: Vec<u8>, offsets: Vec<u32>) -> Result<(), JsValue> {
        *of_type(self.parts.values.texts_mut())? = TextParts { bytes, offsets };
        Ok(())
    }

    /// Whole days since 1970-01-01, not the serial numbers of a sheet.
    #[wasm_bindgen(js_name = setDates)]
    pub fn set_dates(&mut self, values: Vec<i32>) -> Result<(), JsValue> {
        *of_type(self.parts.values.dates_mut())? = values;
        Ok(())
    }

    /// Microseconds since 1970-01-01T00:00:00, without a time zone.
    #[wasm_bindgen(js_name = setDateTimes)]
    pub fn set_date_times(&mut self, values: Vec<i64>) -> Result<(), JsValue> {
        *of_type(self.parts.values.date_times_mut())? = values;
        Ok(())
    }

    /// For each row its type, and the place of its value in the buffer of that type.
    #[wasm_bindgen(js_name = setMixed)]
    pub fn set_mixed(&mut self, tags: Vec<u8>, indexes: Vec<u32>) -> Result<(), JsValue> {
        let mixed = of_type(self.parts.values.mixed_mut())?;
        mixed.tags = tags;
        mixed.indexes = indexes;
        Ok(())
    }
}

impl ColumnBuilder {
    pub(crate) fn into_parts(self) -> ColumnParts {
        self.parts
    }
}

/// One column on its way out.
#[wasm_bindgen]
#[derive(Debug)]
pub struct QueryColumn {
    parts: ColumnParts,
}

impl From<ColumnParts> for QueryColumn {
    fn from(parts: ColumnParts) -> Self {
        Self { parts }
    }
}

impl QueryColumn {
    fn texts(&mut self) -> Result<&mut TextParts, JsValue> {
        of_type(self.parts.values.texts_mut())
    }

    fn mixed(&mut self) -> Result<&mut MixedParts, JsValue> {
        of_type(self.parts.values.mixed_mut())
    }
}

#[wasm_bindgen]
impl QueryColumn {
    #[wasm_bindgen(getter, js_name = columnType)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen cannot export a const fn"
    )]
    pub fn column_type(&self) -> u8 {
        type_code(self.parts.column.column_type)
    }

    #[wasm_bindgen(getter, js_name = id)]
    #[must_use]
    pub fn id(&self) -> String {
        self.parts.column.id.as_str().to_owned()
    }

    #[wasm_bindgen(getter, js_name = name)]
    #[must_use]
    pub fn name(&self) -> String {
        self.parts.column.name.as_str().to_owned()
    }

    #[wasm_bindgen(js_name = takeErrorPool)]
    pub fn take_error_pool(&mut self) -> Vec<String> {
        mem::take(&mut self.parts.error_codes)
    }

    /// Bit i is set only when row i is neither null nor an error.
    #[wasm_bindgen(js_name = takeValidity)]
    pub fn take_validity(&mut self) -> Vec<u8> {
        mem::take(&mut self.parts.valid)
    }

    #[wasm_bindgen(js_name = errorRows)]
    #[must_use]
    pub fn error_rows(&self) -> Vec<u32> {
        self.parts.errors.iter().map(|error| error.0).collect()
    }

    /// For each error row, the place of its code in the error pool.
    #[wasm_bindgen(js_name = errorCodes)]
    #[must_use]
    pub fn error_codes(&self) -> Vec<u32> {
        self.parts.errors.iter().map(|error| error.1).collect()
    }

    #[wasm_bindgen(js_name = takeNumbers)]
    pub fn take_numbers(&mut self) -> Result<Vec<f64>, JsValue> {
        of_type(self.parts.values.numbers_mut()).map(mem::take)
    }

    #[wasm_bindgen(js_name = takeLogical)]
    pub fn take_logical(&mut self) -> Result<Vec<u8>, JsValue> {
        of_type(self.parts.values.logical_mut()).map(mem::take)
    }

    #[wasm_bindgen(js_name = takeText)]
    pub fn take_text(&mut self) -> Result<Vec<u8>, JsValue> {
        self.texts().map(|texts| mem::take(&mut texts.bytes))
    }

    /// Where each text starts, and then the length of all of them.
    #[wasm_bindgen(js_name = takeOffsets)]
    pub fn take_offsets(&mut self) -> Result<Vec<u32>, JsValue> {
        self.texts().map(|texts| mem::take(&mut texts.offsets))
    }

    #[wasm_bindgen(js_name = takeDates)]
    pub fn take_dates(&mut self) -> Result<Vec<i32>, JsValue> {
        of_type(self.parts.values.dates_mut()).map(mem::take)
    }

    #[wasm_bindgen(js_name = takeDateTimes)]
    pub fn take_date_times(&mut self) -> Result<Vec<i64>, JsValue> {
        of_type(self.parts.values.date_times_mut()).map(mem::take)
    }

    #[wasm_bindgen(js_name = takeTags)]
    pub fn take_tags(&mut self) -> Result<Vec<u8>, JsValue> {
        self.mixed().map(|mixed| mem::take(&mut mixed.tags))
    }

    #[wasm_bindgen(js_name = takeIndexes)]
    pub fn take_indexes(&mut self) -> Result<Vec<u32>, JsValue> {
        self.mixed().map(|mixed| mem::take(&mut mixed.indexes))
    }
}
