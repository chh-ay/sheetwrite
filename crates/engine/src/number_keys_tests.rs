//! Rows that share a hash are compared one by one, so different rows of small
//! whole numbers, the hardest ordinary data, must hardly ever share one.

use std::hash::{BuildHasher, Hash};

use rustc_hash::{FxBuildHasher, FxHashSet};

use crate::convert::{div_floor, f64_from_usize};
use crate::dax::filter::ValueKey;
use crate::eval::analysis::grouping::{key_part, same_group_value};
use crate::types::{FormulaError, Value};

const ROWS: usize = 100_000;

/// A row of 1, 2, 4, 8 and 16, another one for each `row`.
fn codes(row: usize) -> [Value; 8] {
    let powers = [1, 5, 25, 125, 625, 3_125, 15_625, 78_125];
    powers.map(|power| Value::Number(f64_from_usize(1 << (div_floor(row, power) % 5))))
}

fn hash_count<Key: Hash>(key_of: impl Fn(&Value) -> Key) -> usize {
    let hashes: FxHashSet<u64> = (0..ROWS)
        .map(|row| FxBuildHasher.hash_one(codes(row).iter().map(&key_of).collect::<Vec<_>>()))
        .collect();
    hashes.len()
}

#[test]
fn different_rows_of_a_pivot_table_rarely_share_a_hash() {
    let count = hash_count(|value| key_part(value).unwrap());
    assert!(count > ROWS - 100, "{count} hashes");
}

/// An edited row stays in its group when this comparison says so, without a
/// look at the key that the group is found by.
#[test]
fn values_are_one_group_exactly_when_their_keys_are_equal() {
    let mut values = vec![
        Value::Blank,
        Value::Bool(false),
        Value::Bool(true),
        Value::Error(FormulaError::DivZero),
    ];
    values.extend([0.0, -0.0, 1.0, 0.1 + 0.2, 0.3, f64::INFINITY].map(Value::Number));
    let texts = [
        "", " ", "0", "1", "FALSE", "east", "East", "straße", "STRASSE", "STRAẞE", "k", "\u{212a}",
        "İ", "i", "i\u{307}", "ΟΔΟΣ", "οδος", "οδοσ", "e\u{301}", "é", "É",
    ];
    values.extend(texts.map(Value::text));

    for left in &values {
        for right in &values {
            let have_one_key = key_part(left).is_ok() && key_part(left) == key_part(right);
            assert_eq!(
                same_group_value(left, right),
                have_one_key,
                "{left:?}, {right:?}"
            );
        }
    }
}

#[test]
fn different_rows_of_a_data_model_rarely_share_a_hash() {
    let count = hash_count(ValueKey::of);
    assert!(count > ROWS - 100, "{count} hashes");
}
