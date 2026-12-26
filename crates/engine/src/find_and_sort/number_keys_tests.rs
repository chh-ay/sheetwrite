//! Rows that share a hash are compared one by one, so different rows of small
//! whole numbers, the hardest ordinary data, must hardly ever share one.

use std::hash::{BuildHasher, Hash};

use rustc_hash::{FxBuildHasher, FxHashSet};

use crate::calculate::analysis::grouping::key_part;
use crate::convert::f64_from_usize;
use crate::data_model::dax::filter::ValueKey;
use crate::value::types::Value;

const ROWS: usize = 100_000;

/// A row of 1, 2, 4, 8 and 16, another one for each `row`.
fn codes(row: usize) -> [Value; 8] {
    let powers = [1, 5, 25, 125, 625, 3_125, 15_625, 78_125];
    powers.map(|power| Value::Number(f64_from_usize(1 << ((row / power) % 5))))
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

#[test]
fn different_rows_of_a_data_model_rarely_share_a_hash() {
    let count = hash_count(ValueKey::of);
    assert!(count > ROWS - 100, "{count} hashes");
}
