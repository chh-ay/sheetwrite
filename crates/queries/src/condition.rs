//! A condition finds its columns once, before the first row. For each row it follows M's logic
//! of true, false and null.

use std::cmp::Ordering;

use sheetwrite_document::address::ColumnId;
use sheetwrite_document::cells::ScalarValue;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryCondition;
use sheetwrite_document::query::QueryConditions;
use sheetwrite_document::query::QueryOperator;

use crate::buffers::at;
use crate::column::{compare, Rows, Value};
use crate::limits::Diagnostic;

const fn literal_value(value: &ScalarValue) -> Value<'_> {
    match value {
        ScalarValue::Null => Value::Null,
        ScalarValue::Logical(logical) => Value::Logical(*logical),
        ScalarValue::Number(number) => Value::Number(number.get()),
        ScalarValue::Text(text) => Value::Text(text.as_str()),
    }
}

pub(crate) enum CompiledCondition<'a> {
    Compare {
        column: usize,
        operator: QueryOperator,
        value: Value<'a>,
    },
    IsNull(usize),
    IsTrue(usize),
    Contains {
        column: usize,
        text: &'a str,
    },
    And(Vec<Self>),
    Or(Vec<Self>),
    Not(Box<Self>),
}

/// The place of a column that is mixed or for which `fits` holds.
fn typed_column(
    rows: &Rows<'_>,
    id: &ColumnId,
    fits: impl FnOnce(QueryColumnType) -> bool,
) -> Result<usize, Diagnostic> {
    let index = rows.column_index(id)?;
    let column_type = at(rows.columns, index)?.column_type();
    if column_type == QueryColumnType::Mixed || fits(column_type) {
        Ok(index)
    } else {
        Err(Diagnostic::new("type"))
    }
}

pub(crate) fn compile_condition<'a>(
    rows: &Rows<'_>,
    condition: &'a QueryCondition,
) -> Result<CompiledCondition<'a>, Diagnostic> {
    let all = |conditions: &'a QueryConditions| {
        let compiled = conditions.as_slice().iter();
        compiled
            .map(|inner| compile_condition(rows, inner))
            .collect::<Result<Vec<_>, _>>()
    };

    Ok(match condition {
        QueryCondition::Compare(comparison) => {
            let value = literal_value(&comparison.value);
            let fits = |column_type| value.column_type().is_none_or(|own| own == column_type);
            CompiledCondition::Compare {
                column: typed_column(rows, &comparison.column_id, fits)?,
                operator: comparison.operator,
                value,
            }
        }
        QueryCondition::IsNull(id) => CompiledCondition::IsNull(rows.column_index(id)?),
        QueryCondition::IsTrue(id) => {
            let is_logical = |column_type| column_type == QueryColumnType::Logical;
            CompiledCondition::IsTrue(typed_column(rows, id, is_logical)?)
        }
        QueryCondition::Contains(search) => {
            let column = rows.column_index(&search.column_id)?;
            if at(rows.columns, column)?.column_type() != QueryColumnType::Text {
                return Err(Diagnostic::new("type"));
            }

            CompiledCondition::Contains {
                column,
                text: &search.text,
            }
        }
        QueryCondition::And(conditions) => CompiledCondition::And(all(conditions)?),
        QueryCondition::Or(conditions) => CompiledCondition::Or(all(conditions)?),
        QueryCondition::Not(inner) => {
            CompiledCondition::Not(Box::new(compile_condition(rows, inner)?))
        }
    })
}

fn checked_value<'a>(rows: &Rows<'a>, column: usize, row: usize) -> Result<Value<'a>, Diagnostic> {
    let value = rows.value(column, row)?;
    if matches!(value, Value::Error(_)) {
        return Err(Diagnostic {
            column: Some(at(rows.columns, column)?.id().as_str().to_owned()),
            row: Some(row),
            ..Diagnostic::new("predicate-error")
        });
    }

    Ok(value)
}

/// Only `Some(true)` selects a row; null survives nested logical expressions.
pub(crate) fn test_condition(
    rows: &Rows<'_>,
    row: usize,
    condition: &CompiledCondition<'_>,
) -> Result<Option<bool>, Diagnostic> {
    Ok(match condition {
        CompiledCondition::Compare {
            column,
            operator,
            value: right,
        } => {
            let left = checked_value(rows, *column, row)?;

            // In M, an ordering operator with a null operand gives null.
            // https://learn.microsoft.com/powerquery-m/m-spec-operators#relational-operators
            if !matches!(operator, QueryOperator::Equal | QueryOperator::NotEqual) {
                if left == Value::Null || *right == Value::Null {
                    return Ok(None);
                }

                if left.column_type() != right.column_type() {
                    return Err(Diagnostic::new("predicate-type"));
                }
            }

            let order = compare(left, *right);
            Some(match operator {
                QueryOperator::Equal => order == Ordering::Equal,
                QueryOperator::NotEqual => order != Ordering::Equal,
                QueryOperator::Less => order == Ordering::Less,
                QueryOperator::LessOrEqual => order != Ordering::Greater,
                QueryOperator::Greater => order == Ordering::Greater,
                QueryOperator::GreaterOrEqual => order != Ordering::Less,
            })
        }
        CompiledCondition::IsNull(column) => {
            Some(checked_value(rows, *column, row)? == Value::Null)
        }
        CompiledCondition::IsTrue(column) => match checked_value(rows, *column, row)? {
            Value::Logical(value) => Some(value),
            Value::Null => None,
            Value::Error(_)
            | Value::Number(_)
            | Value::Text(_)
            | Value::Date(_)
            | Value::DateTime(_) => return Err(Diagnostic::new("predicate-type")),
        },
        CompiledCondition::Contains { column, text } => match checked_value(rows, *column, row)? {
            Value::Text(value) => Some(value.contains(text)),
            Value::Null => None,
            Value::Error(_)
            | Value::Number(_)
            | Value::Logical(_)
            | Value::Date(_)
            | Value::DateTime(_) => return Err(Diagnostic::new("predicate-type")),
        },
        CompiledCondition::And(conditions) => {
            let mut result = Some(true);

            for child in conditions {
                match test_condition(rows, row, child)? {
                    Some(false) => return Ok(Some(false)),
                    None => result = None,
                    Some(true) => {}
                }
            }

            result
        }
        CompiledCondition::Or(conditions) => {
            let mut result = Some(false);

            for child in conditions {
                match test_condition(rows, row, child)? {
                    Some(true) => return Ok(Some(true)),
                    None => result = None,
                    Some(false) => {}
                }
            }

            result
        }
        CompiledCondition::Not(inner) => test_condition(rows, row, inner)?.map(|value| !value),
    })
}
