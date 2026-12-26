use sheetwrite_document::document::ObjectId;
use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnIds;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryCondition;
use sheetwrite_document::query::QueryRename;
use sheetwrite_document::query::QueryRenames;
use sheetwrite_document::query::QueryStep;
use sheetwrite_document::query::QuerySteps;
use sheetwrite_document::query::QueryTypeChange;

use crate::budget::OutputBudget;
use crate::buffers::{at, at_mut, row_index};
use crate::calendar::{date_from_text, datetime_from_text};
use crate::column::{
    formatted, validate_renamed, Batch, Column, SelectedBatch, Value, CONVERSION_ERROR,
};
use crate::condition::{compile_condition, test_condition};
use crate::keys::indexes;
use crate::limits::{Diagnostic, Limits};

/// Runs the steps in order. A failure inside a step carries the index of that step. `inputs`
/// are the results of the queries that the steps join.
pub fn execute(
    source: Batch,
    steps: &QuerySteps,
    inputs: &[(ObjectId, Batch)],
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    if steps.as_slice().len() > limits.max_steps {
        return Err(Diagnostic::limit());
    }

    // Not every batch comes from `parse_source`, so the input shape is checked here too.
    limits.shape(source.row_count(), source.columns.len())?;

    // Join, group and unpivot check the shape limit inside the step, so a failure carries its
    // index; the other steps keep or shrink the shape.
    let mut batch = SelectedBatch::from(source);
    for (step_index, step) in steps.as_slice().iter().enumerate() {
        batch = apply_step(batch, step, inputs, limits).map_err(|mut issue| {
            issue.step = Some(step_index);
            issue
        })?;
    }

    batch.into_result(limits)
}

/// The output columns depend on the input columns alone, so a batch without rows gives them too.
fn apply_step(
    batch: SelectedBatch,
    step: &QueryStep,
    inputs: &[(ObjectId, Batch)],
    limits: &Limits,
) -> Result<SelectedBatch, Diagnostic> {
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

            let sides = (batch.rows(), right.all_rows());
            crate::join::join(sides, &join.keys, join.kind, limits).map(SelectedBatch::from)
        }
        QueryStep::Group(grouping) => {
            crate::group::group(&batch.rows(), grouping, limits).map(SelectedBatch::from)
        }
        QueryStep::Unpivot(unpivot) => {
            crate::unpivot::unpivot(&batch.rows(), unpivot, limits).map(SelectedBatch::from)
        }
    }
}

/// [`apply_step`] on a table without rows, for the columns that the step gives.
pub(crate) fn columns_after(
    table: Batch,
    step: &QueryStep,
    inputs: &[(ObjectId, Batch)],
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    apply_step(table.into(), step, inputs, limits)?.into_batch(limits)
}

fn filter(
    mut batch: SelectedBatch,
    condition: &QueryCondition,
) -> Result<SelectedBatch, Diagnostic> {
    let compiled = compile_condition(&batch.rows(), condition)?;
    batch.keep(|rows, row| Ok(test_condition(rows, row, &compiled)? == Some(true)))?;

    Ok(batch)
}

fn select(mut batch: SelectedBatch, ids: &QueryColumnIds) -> Result<SelectedBatch, Diagnostic> {
    let selected = indexes(&batch.rows(), ids)?;
    let mut owned: Vec<Option<Column>> = batch.columns_mut().drain(..).map(Some).collect();
    let mut columns = Vec::with_capacity(selected.len());

    for index in selected {
        let column = at_mut(&mut owned, row_index(index)?)?
            .take()
            .ok_or_else(|| Diagnostic::new("duplicate-column"))?;
        columns.push(column);
    }

    *batch.columns_mut() = columns;
    Ok(batch)
}

fn rename(mut batch: SelectedBatch, renames: &QueryRenames) -> Result<SelectedBatch, Diagnostic> {
    let mut renamed = Vec::with_capacity(renames.as_slice().len());
    for QueryRename { column_id, name } in renames.as_slice() {
        let column = batch.rows().column_index(column_id)?;
        if renamed.contains(&column) {
            return Err(Diagnostic::new("duplicate-column"));
        }

        at_mut(batch.columns_mut(), column)?
            .spec
            .name
            .clone_from(name);
        renamed.push(column);
    }

    validate_renamed(batch.columns(), &renamed)?;
    Ok(batch)
}

fn change_type(
    batch: SelectedBatch,
    change: &QueryTypeChange,
    limits: &Limits,
) -> Result<SelectedBatch, Diagnostic> {
    let index = batch.rows().column_index(&change.column_id)?;
    // A column that keeps its type can still lose its errors.
    let keeps_type = at(batch.columns(), index)?.column_type() == change.column_type;
    if keeps_type && !change.turns_errors_into_null {
        return Ok(batch);
    }

    let mut changed = batch.into_batch(limits)?;
    let source = at(&changed.columns, index)?;
    let mut converted = Column::new(QueryColumn {
        column_type: change.column_type,
        ..source.spec.clone()
    });

    let mut budget = OutputBudget::new(limits);
    for row in 0..changed.rows {
        let value = source.value(row)?;
        if !change.turns_errors_into_null {
            push_converted(&mut converted, value, &mut budget)?;
        } else if matches!(value, Value::Error(_)) {
            budget.push(&mut converted, Value::Null)?;
        } else {
            push_converted_or(&mut converted, value, Value::Null, &mut budget)?;
        }
    }

    *at_mut(&mut changed.columns, index)? = converted;
    Ok(changed.into())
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
