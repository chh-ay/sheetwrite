//! Group keys and value rules shared by `GROUPBY`/`PIVOTBY` and pivot tables.
//!
//! Both features must put the same values in one group, order groups the
//! same way, and count the same cells as numbers, so the rules live here once.

use std::cmp::Ordering;

use super::super::super::value::{aggregate_number, compare_sorted, differ_only_in_case};
use crate::types::{FormulaError, Value};

/// The label of a subtotal or grand-total row or column.
pub(crate) const TOTAL_LABEL: &str = "Total";

/// A hash bucket for a group key. A blank, zero, `FALSE` and empty text are
/// four keys, as Excel groups them; [`compare_group_values`] then
/// separates unequal keys inside a bucket.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub(crate) enum KeyPart {
    Blank,
    Number(u64),
    /// Of a pivot table: the text in small letters.
    Text(String),
    /// Of GROUPBY and PIVOTBY: the text key, so "straße" and "strasse" are one group.
    TextKey(Vec<u8>),
    Bool(bool),
    Error(FormulaError),
}

/// A pivot table has no error keys; GROUPBY uses [`KeyPart::Error`].
pub(crate) fn key_part(value: &Value) -> Result<KeyPart, FormulaError> {
    Ok(match value {
        Value::Blank => KeyPart::Blank,
        // -0 and 0 are one key.
        Value::Number(number) if *number == 0.0 => KeyPart::Number(0.0_f64.to_bits()),
        Value::Number(number) if number.is_finite() => KeyPart::Number(number.to_bits()),
        Value::Number(_) => return Err(FormulaError::Num),
        Value::Text(text) => KeyPart::Text(text.to_lowercase()),
        Value::Bool(boolean) => KeyPart::Bool(*boolean),
        Value::Error(error) => return Err(*error),
    })
}

pub(crate) fn compare_group_values(left: &Value, right: &Value) -> Ordering {
    compare_sorted(left, right, false)
}

/// Whether `candidate` is a key value in the same pivot group as `item`: texts
/// differ at most in case.
pub(crate) fn same_group_value(candidate: &Value, item: &Value) -> bool {
    match (candidate, item) {
        (Value::Text(left), Value::Text(right)) => differ_only_in_case(left, right),
        _ => key_part(candidate).is_ok() && compare_group_values(candidate, item).is_eq(),
    }
}

/// How a value from a range takes part in `SUM`, `AVERAGE`, `MIN` and `MAX`:
/// a number counts, text, booleans and blanks are skipped, and an error
/// stops the aggregate.
pub(crate) fn range_number(value: &Value) -> Result<Option<f64>, FormulaError> {
    aggregate_number(value, true)
}
