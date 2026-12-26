//! The JavaScript exports of the query steps, in a module of its own: a page loads it only when
//! it uses queries. Definitions come as the document's JSON, values as one buffer per column.
#![cfg(target_arch = "wasm32")]

pub mod columns;
pub mod power_query;

use std::mem;

use columns::{ColumnBuilder, QueryColumn};
use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_document::document::ObjectId;
use sheetwrite_document::query::QuerySource;
use sheetwrite_document::query::QuerySteps;
use sheetwrite_document::record::from_json;
use sheetwrite_document::record::RecordError;
use sheetwrite_queries::{Batch, Column, Diagnostic, Limits};
use wasm_bindgen::prelude::*;

/// A thrown failure carries stable codes and coordinates, never source data.
#[wasm_bindgen]
#[derive(Debug)]
pub struct QueryFailure {
    issue: Diagnostic,
}

#[wasm_bindgen]
impl QueryFailure {
    #[wasm_bindgen(js_name = takeCode)]
    pub fn take_code(&mut self) -> String {
        mem::take(&mut self.issue.code)
    }

    #[wasm_bindgen(js_name = takeColumn)]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen cannot export a const fn"
    )]
    pub fn take_column(&mut self) -> Option<String> {
        self.issue.column.take()
    }

    #[wasm_bindgen(getter, js_name = step)]
    #[must_use]
    pub fn step(&self) -> Option<u32> {
        self.issue.step.map(u32_from_usize)
    }

    #[wasm_bindgen(getter, js_name = row)]
    #[must_use]
    pub fn row(&self) -> Option<u32> {
        self.issue.row.map(u32_from_usize)
    }
}

pub(crate) fn thrown(issue: Diagnostic) -> JsValue {
    QueryFailure { issue }.into()
}

pub(crate) fn invalid_definition(error: &RecordError) -> JsValue {
    let is_too_long = matches!(error, RecordError::TooManyEntries { .. });
    thrown(Diagnostic::new(if is_too_long {
        "limit"
    } else {
        "definition"
    }))
}

/// Some rows of columns. Taking a column out leaves its place empty.
#[wasm_bindgen]
#[derive(Debug)]
pub struct QueryBatch {
    columns: Vec<Option<Column>>,
    rows: u32,
}

#[wasm_bindgen]
impl QueryBatch {
    #[wasm_bindgen(constructor)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen cannot export a const fn"
    )]
    pub fn new(rows: u32) -> Self {
        Self {
            columns: Vec::new(),
            rows,
        }
    }

    #[wasm_bindgen(js_name = addColumn)]
    pub fn add_column(&mut self, column: ColumnBuilder) -> Result<(), JsValue> {
        let built = Column::from_parts(column.into_parts(), usize_from_u32(self.rows));
        self.columns.push(Some(built.map_err(thrown)?));
        Ok(())
    }

    #[wasm_bindgen(getter, js_name = rowCount)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen cannot export a const fn"
    )]
    pub fn row_count(&self) -> u32 {
        self.rows
    }

    #[wasm_bindgen(getter, js_name = columnCount)]
    #[must_use]
    pub fn column_count(&self) -> u32 {
        u32_from_usize(self.columns.len())
    }

    /// Hands one column over; the same one a second time is an error.
    #[wasm_bindgen(js_name = takeColumn)]
    pub fn take_column(&mut self, index: u32) -> Result<QueryColumn, JsValue> {
        let column = self
            .columns
            .get_mut(usize_from_u32(index))
            .and_then(Option::take)
            .ok_or_else(|| thrown(Diagnostic::new("column")))?;

        Ok(column.into_parts().into())
    }
}

impl QueryBatch {
    fn into_batch(self, limits: &Limits) -> Result<Batch, JsValue> {
        let columns = self
            .columns
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| thrown(Diagnostic::new("consumed")))?;

        Batch::new(columns, usize_from_u32(self.rows), limits).map_err(thrown)
    }
}

impl From<Batch> for QueryBatch {
    fn from(batch: Batch) -> Self {
        let rows = u32_from_usize(batch.row_count());
        Self {
            columns: batch.into_columns().into_iter().map(Some).collect(),
            rows,
        }
    }
}

/// Limits and named inputs for any number of runs. Freeing it frees the inputs.
#[wasm_bindgen]
#[derive(Debug)]
pub struct QueryRunner {
    inputs: Vec<(ObjectId, Batch)>,
    limits: Limits,
}

#[wasm_bindgen]
impl QueryRunner {
    #[wasm_bindgen(constructor)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen cannot export a const fn"
    )]
    pub fn new(
        max_rows: u32,
        max_cells: u32,
        max_source_bytes: u32,
        max_output_bytes: u32,
        max_steps: u32,
    ) -> Self {
        Self {
            inputs: Vec::new(),
            limits: Limits {
                max_rows: usize_from_u32(max_rows),
                max_cells: usize_from_u32(max_cells),
                max_source_bytes: usize_from_u32(max_source_bytes),
                max_output_bytes: usize_from_u32(max_output_bytes),
                max_steps: usize_from_u32(max_steps),
            },
        }
    }

    /// `source` is the document's JSON of a query source.
    #[wasm_bindgen(js_name = parseSource)]
    pub fn parse_source(&self, bytes: &[u8], source: &str) -> Result<QueryBatch, JsValue> {
        let definition: QuerySource =
            from_json(source).map_err(|error| invalid_definition(&error))?;

        sheetwrite_queries::parse_source(bytes, &definition, &self.limits)
            .map(QueryBatch::from)
            .map_err(thrown)
    }

    /// A second input with the same id fails instead of replacing the first.
    #[wasm_bindgen(js_name = addInput)]
    pub fn add_input(&mut self, id: &str, batch: QueryBatch) -> Result<(), JsValue> {
        let Some(query_id) = ObjectId::new(id) else {
            return Err(thrown(Diagnostic::new("input")));
        };
        if self.inputs.iter().any(|input| input.0 == query_id) {
            return Err(thrown(Diagnostic::new("duplicate-input")));
        }

        self.inputs
            .push((query_id, batch.into_batch(&self.limits)?));
        Ok(())
    }

    /// `steps` is the document's JSON of a query's steps.
    #[wasm_bindgen(js_name = execute)]
    pub fn execute(&self, source: QueryBatch, steps: &str) -> Result<QueryBatch, JsValue> {
        let definition: QuerySteps =
            from_json(steps).map_err(|error| invalid_definition(&error))?;
        let batch = source.into_batch(&self.limits)?;

        sheetwrite_queries::execute(batch, &definition, &self.inputs, &self.limits)
            .map(QueryBatch::from)
            .map_err(thrown)
    }
}
