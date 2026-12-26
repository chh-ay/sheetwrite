use sheetwrite_document::document::ObjectId;
use sheetwrite_document::query::{
    QueryColumn, QueryColumnIds, QueryColumnType, QueryCondition, QueryRename, QueryRenames,
    QueryStep, QuerySteps, QueryTypeChange,
};

use crate::budget::OutputBudget;
use crate::buffers::{at, at_mut, flat_index, row_index};
use crate::calendar::{date_from_text, datetime_from_text};
use crate::column::{formatted, validate_renamed, Batch, Column, Value};
use crate::condition::{compile_condition, test_condition};
use crate::keys::indexes;
use crate::limits::{Diagnostic, Limits};

const CONVERSION_ERROR: Value<'static> = Value::Error("conversion");

/// Runs the steps in order. A failure inside a step carries the index of that step. `inputs`
/// are the results of the queries that the steps join.
pub fn execute(
    mut batch: Batch,
    steps: &QuerySteps,
    inputs: &[(ObjectId, Batch)],
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    if steps.as_slice().len() > limits.max_steps {
        return Err(Diagnostic::limit());
    }

    // Not every batch comes from `parse_source`, so the input shape is checked here too.
    limits.shape(batch.row_count(), batch.columns.len())?;

    // Join, group and unpivot check the shape limit inside the step, so a failure carries its
    // index; the other steps keep or shrink the shape.
    for (step_index, step) in steps.as_slice().iter().enumerate() {
        batch = apply_step(batch, step, inputs, limits).map_err(|mut issue| {
            issue.step = Some(step_index);
            issue
        })?;
    }

    batch.validate_budget(limits)?;

    batch.materialize(limits)
}

/// The output columns depend on the input columns alone, so a batch without rows gives them too.
pub(crate) fn apply_step(
    batch: Batch,
    step: &QueryStep,
    inputs: &[(ObjectId, Batch)],
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    match step {
        QueryStep::Filter(condition) => filter(batch, condition),
        QueryStep::Select(ids) => select(batch, ids),
        QueryStep::Rename(renames) => rename(batch, renames),
        QueryStep::ChangeType(change) => change_type(batch, change, limits),
        QueryStep::Join(join) => {
            let right = inputs
                .iter()
                .find(|entry| entry.0 == join.query_id)
                .map(|entry| &entry.1)
                .ok_or_else(|| Diagnostic::new("input"))?;

            crate::join::join(&batch, right, &join.keys, join.kind, limits)
        }
        QueryStep::Group(grouping) => crate::group::group(&batch, grouping, limits),
        QueryStep::Unpivot(unpivot) => crate::unpivot::unpivot(&batch, unpivot, limits),
    }
}

fn filter(mut batch: Batch, condition: &QueryCondition) -> Result<Batch, Diagnostic> {
    let compiled = compile_condition(&batch, condition)?;
    let mut selected = Vec::new();

    for row in 0..batch.row_count() {
        if test_condition(&batch, row, &compiled)? == Some(true) {
            let physical = if let Some(rows) = &batch.selection {
                *at(rows, row)?
            } else {
                flat_index(row)?
            };
            selected.push(physical);
        }
    }

    batch.selection = Some(selected);
    Ok(batch)
}

fn select(mut batch: Batch, ids: &QueryColumnIds) -> Result<Batch, Diagnostic> {
    let selected = indexes(&batch, ids)?;
    let mut owned: Vec<Option<Column>> = batch.columns.into_iter().map(Some).collect();
    let mut columns = Vec::with_capacity(selected.len());

    for index in selected {
        let column = at_mut(&mut owned, row_index(index)?)?
            .take()
            .ok_or_else(|| Diagnostic::new("duplicate-column"))?;
        columns.push(column);
    }

    batch.columns = columns;
    Ok(batch)
}

fn rename(mut batch: Batch, renames: &QueryRenames) -> Result<Batch, Diagnostic> {
    let mut renamed = Vec::with_capacity(renames.as_slice().len());
    for QueryRename { column_id, name } in renames.as_slice() {
        let column = batch.column_index(column_id)?;
        if renamed.contains(&column) {
            return Err(Diagnostic::new("duplicate-column"));
        }

        at_mut(&mut batch.columns, column)?
            .spec
            .name
            .clone_from(name);
        renamed.push(column);
    }

    validate_renamed(&batch.columns, &renamed)?;
    Ok(batch)
}

fn change_type(
    batch: Batch,
    change: &QueryTypeChange,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    let index = batch.column_index(&change.column_id)?;
    // A column that keeps its type can still lose its errors.
    let keeps_type = at(&batch.columns, index)?.column_type() == change.column_type;
    if keeps_type && !change.turns_errors_into_null {
        return Ok(batch);
    }

    let mut materialized = batch.materialize(limits)?;
    let source = at(&materialized.columns, index)?;
    let mut converted = Column::new(QueryColumn {
        column_type: change.column_type,
        ..source.spec.clone()
    });

    let mut budget = OutputBudget::new(limits);
    for row in 0..materialized.rows {
        let value = source.value(row)?;
        if !change.turns_errors_into_null {
            push_converted(&mut converted, value, &mut budget)?;
        } else if matches!(value, Value::Error(_)) {
            budget.push(&mut converted, Value::Null)?;
        } else {
            push_converted_or(&mut converted, value, Value::Null, &mut budget)?;
        }
    }

    *at_mut(&mut materialized.columns, index)? = converted;
    Ok(materialized)
}

/// Converts to the type of the column. A value without a conversion becomes an error.
pub(crate) fn push_converted(
    column: &mut Column,
    value: Value<'_>,
    budget: &mut OutputBudget,
) -> Result<(), Diagnostic> {
    push_converted_or(column, value, CONVERSION_ERROR, budget)
}

fn push_converted_or(
    column: &mut Column,
    value: Value<'_>,
    without_conversion: Value<'static>,
    budget: &mut OutputBudget,
) -> Result<(), Diagnostic> {
    if matches!(value, Value::Null | Value::Error(_))
        || column.column_type() == QueryColumnType::Mixed
        || value.column_type() == Some(column.column_type())
    {
        return budget.push(column, value);
    }

    if column.column_type() == QueryColumnType::Text {
        if let Some(text) = formatted(value) {
            return budget.push(column, Value::Text(&text));
        }
    }

    let converted = match (value, column.column_type()) {
        (Value::Text(text), QueryColumnType::Number) => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Value::Number),
        (Value::Text("true"), QueryColumnType::Logical) => Some(Value::Logical(true)),
        (Value::Text("false"), QueryColumnType::Logical) => Some(Value::Logical(false)),
        (Value::Text(text), QueryColumnType::Date) => date_from_text(text).map(Value::Date),
        (Value::Text(text), QueryColumnType::DateTime) => {
            datetime_from_text(text).map(Value::DateTime)
        }
        _ => None,
    };

    budget.push(column, converted.unwrap_or(without_conversion))
}
