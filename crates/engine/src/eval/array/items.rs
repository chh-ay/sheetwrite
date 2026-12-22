//! How UNIQUE tells its items apart: a hash that equal items share, and the
//! equality that settles a shared hash.

use std::cmp::Ordering;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use sheetwrite_base::push_text_key;

use crate::types::{FormulaError, Value};

use super::super::range_view::RowReader;
use super::super::value::compare_values;

/// The hash of UNIQUE item `item`: a row, or a column when `by_col`. A row
/// is read as one slice, a column value by value. A number hashes `-0` as
/// `0` and text hashes its text key, so equal numbers and equal texts hash
/// alike. `text_key` is a buffer that the items of one call share.
pub(super) fn item_hash(
    array: RowReader<'_>,
    item: usize,
    by_col: bool,
    text_key: &mut Vec<u8>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    if by_col {
        for row in 0..array.shape().0 {
            hash_item_value(array.value(row, item), &mut hasher, text_key);
        }
    } else {
        for value in array.row(item) {
            hash_item_value(Some(value), &mut hasher, text_key);
        }
    }
    hasher.finish()
}

/// Feeds one value of a UNIQUE item to `hasher`, `None` for a cell past the
/// array's edge.
pub(super) fn hash_item_value(
    value: Option<&Value>,
    hasher: &mut DefaultHasher,
    text_key: &mut Vec<u8>,
) {
    match value {
        Some(Value::Number(number)) => {
            0u8.hash(hasher);
            let bits = if *number == 0.0 { 0 } else { number.to_bits() };
            bits.hash(hasher);
        }
        Some(Value::Text(text)) => {
            1u8.hash(hasher);
            text_key.clear();
            push_text_key(text, text_key);
            text_key.hash(hasher);
        }
        Some(Value::Bool(flag)) => {
            2u8.hash(hasher);
            flag.hash(hasher);
        }
        Some(Value::Blank) => 3u8.hash(hasher),
        Some(Value::Error(error)) => {
            4u8.hash(hasher);
            error.slot().hash(hasher);
        }
        None => 5u8.hash(hasher),
    }
}

/// Whether UNIQUE items `left_index` and `right_index` (columns when
/// `by_col`) hold equal values in every position.
pub(super) fn items_equal(
    array: RowReader<'_>,
    left_index: usize,
    right_index: usize,
    by_col: bool,
) -> Result<bool, FormulaError> {
    if !by_col {
        for (left, right) in array.row(left_index).iter().zip(array.row(right_index)) {
            if !item_values_equal(left, right)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    for row in 0..array.shape().0 {
        let left = array.value(row, left_index).ok_or(FormulaError::Ref)?;
        let right = array.value(row, right_index).ok_or(FormulaError::Ref)?;
        if !item_values_equal(left, right)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Excel's UNIQUE keeps an empty cell apart from 0, "" and FALSE, which
/// compare equal to it elsewhere; [`hash_item_value`] buckets it apart too.
pub(super) fn item_values_equal(left: &Value, right: &Value) -> Result<bool, FormulaError> {
    Ok(match (left, right) {
        (Value::Error(left_error), Value::Error(right_error)) => left_error == right_error,
        (Value::Error(_), _) | (_, Value::Error(_)) => false,
        (Value::Blank, other) | (other, Value::Blank) => matches!(other, Value::Blank),
        _ => compare_values(left, right)? == Ordering::Equal,
    })
}
