//! How UNIQUE tells its items apart: a hash that equal items share, and the
//! equality that settles a shared hash.

use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;
use sheetwrite_base::push_text_key;

use crate::types::{FormulaError, Value};

use super::super::value::compare_values;

/// The hash of a UNIQUE item from its values. A number hashes `-0` as `0` and
/// text hashes its text key, so equal numbers and equal texts hash alike.
/// `text_key` is a buffer that the items of one call share.
pub(super) fn item_hash(values: &[Value], text_key: &mut Vec<u8>) -> u64 {
    let mut hasher = FxHasher::default();
    for value in values {
        hash_item_value(value, &mut hasher, text_key);
    }
    hasher.finish()
}

/// Feeds one value of a UNIQUE item to `hasher`.
pub(super) fn hash_item_value(value: &Value, hasher: &mut FxHasher, text_key: &mut Vec<u8>) {
    match value {
        Value::Number(number) => {
            0u8.hash(hasher);
            let bits = if *number == 0.0 { 0 } else { number.to_bits() };
            // As bytes, which `FxHasher` mixes. As a `u64` it is only added and
            // multiplied, and small whole numbers differ in the highest bits
            // alone, so their rows would share few hashes.
            hasher.write(&bits.to_le_bytes());
        }
        Value::Text(text) => {
            1u8.hash(hasher);
            text_key.clear();
            push_text_key(text, text_key);
            text_key.hash(hasher);
        }
        Value::Bool(flag) => {
            2u8.hash(hasher);
            flag.hash(hasher);
        }
        Value::Blank => 3u8.hash(hasher),
        Value::Error(error) => {
            4u8.hash(hasher);
            error.slot().hash(hasher);
        }
    }
}

/// Whether two UNIQUE items hold equal values in every position.
pub(super) fn items_equal(left: &[Value], right: &[Value]) -> Result<bool, FormulaError> {
    for (left_value, right_value) in left.iter().zip(right) {
        if !item_values_equal(left_value, right_value)? {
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
