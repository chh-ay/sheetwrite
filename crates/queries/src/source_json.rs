//! JSON records stream into columns; unknown fields never allocate a row object.

use crate::budget::OutputBudget;
use crate::buffers::{at, at_mut};
use crate::column::{Batch, Column, Value};
use crate::execute::push_converted;
use crate::limits::{Diagnostic, Limits};
use sheetwrite_base::json::JsonError;
use sheetwrite_base::json::JsonKind;
use sheetwrite_base::json::JsonReader;
use sheetwrite_document::query::JsonSource;

impl From<JsonError> for Diagnostic {
    fn from(_: JsonError) -> Self {
        Self::new("json")
    }
}

struct Target<'a> {
    columns: Vec<Column>,
    rows: usize,
    limits: &'a Limits,
    budget: OutputBudget,
}

pub(crate) fn parse(
    bytes: &[u8],
    source: &JsonSource,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    let columns = source.columns.as_slice().iter().cloned();
    let mut target = Target {
        columns: columns.map(Column::new).collect(),
        rows: 0,
        limits,
        budget: OutputBudget::new(limits),
    };

    crate::column::validate_names(&target.columns)?;

    let mut reader = JsonReader::new(bytes);
    follow_path(&mut reader, &mut target, source.path.as_slice())?;
    reader.end()?;

    Batch::new(target.columns, target.rows, limits)
}

/// Each path field names exactly one member; a repeated member is ambiguous.
fn follow_path(
    reader: &mut JsonReader<'_>,
    target: &mut Target<'_>,
    path: &[String],
) -> Result<(), Diagnostic> {
    let Some((field, remaining)) = path.split_first() else {
        return rows(reader, target);
    };

    reader.enter_object()?;
    let mut found = false;

    while let Some(key) = reader.next_key()? {
        if key != field.as_str() {
            reader.skip()?;
            continue;
        }

        if found {
            return Err(Diagnostic::new("json-path"));
        }

        follow_path(reader, target, remaining)?;
        found = true;
    }

    if !found {
        return Err(Diagnostic::new("json-path"));
    }

    Ok(())
}

fn rows(reader: &mut JsonReader<'_>, target: &mut Target<'_>) -> Result<(), Diagnostic> {
    reader.enter_array()?;
    while reader.next_element()? {
        record(reader, target)?;
    }

    Ok(())
}

fn record(reader: &mut JsonReader<'_>, target: &mut Target<'_>) -> Result<(), Diagnostic> {
    target.limits.shape(target.rows + 1, target.columns.len())?;

    reader.enter_object()?;
    while let Some(key) = reader.next_key()? {
        let Some(index) = target
            .columns
            .iter()
            .position(|column| column.name() == key)
        else {
            reader.skip()?;
            continue;
        };

        if at(&target.columns, index)?.len() > target.rows {
            return Err(Diagnostic::new("duplicate-column"));
        }

        scalar(reader, target, index)?;
    }

    // Missing members are null, so every column grows by exactly one row.
    for column in &mut target.columns {
        if column.len() == target.rows {
            target.budget.push(column, Value::Null)?;
        }
    }

    target.rows += 1;
    Ok(())
}

/// Nested arrays and objects are consumed and become `conversion` errors in any column.
fn scalar(
    reader: &mut JsonReader<'_>,
    target: &mut Target<'_>,
    index: usize,
) -> Result<(), Diagnostic> {
    let column = at_mut(&mut target.columns, index)?;
    let budget = &mut target.budget;

    match reader.kind()? {
        JsonKind::Null => {
            reader.null()?;
            push_converted(column, Value::Null, budget)
        }
        JsonKind::Bool => {
            let value = reader.bool()?;
            push_converted(column, Value::Logical(value), budget)
        }
        JsonKind::Number => {
            let value = reader.number()?;
            push_converted(column, Value::Number(value), budget)
        }
        JsonKind::String => {
            let value = reader.string()?;
            push_converted(column, Value::Text(&value), budget)
        }
        JsonKind::Array | JsonKind::Object => {
            reader.skip()?;
            push_converted(column, Value::Error("conversion"), budget)
        }
    }
}
