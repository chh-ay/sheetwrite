//! The engine's shared sorts.
//!
//! Each `sort_unstable_by` or `sort_by` call compiles its own copy of Rust's
//! sort for its element type and comparator, 3 to 25 KB of WASM each. Engine
//! sorts go through the instances here instead: packed integer keys for any
//! order that fits in 64 or 128 bits, one stable index sort with a `dyn`
//! comparator for orders that need a real comparison, and one in-place sort
//! of the dependency index's (cell, formula) pairs.

use std::cmp::Ordering;

use crate::calculate::formula_slots::FormulaId;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet::sheet_handle::SheetHandle;
use crate::value::types::AbsCellKey;

#[inline(never)]
pub(crate) fn sort_u64(keys: &mut [u64]) {
    keys.sort_unstable();
}

#[inline(never)]
pub(crate) fn sort_u128(keys: &mut [u128]) {
    keys.sort_unstable();
}

const SIGN_BIT: u64 = 1 << 63;

/// Sorts `values` ascending through [`sort_u64`], reusing their allocation:
/// flipping the sign bit turns `i64` order into `u64` order.
pub(crate) fn sort_i64(values: Vec<i64>) -> Vec<i64> {
    let mut keys: Vec<u64> = values
        .into_iter()
        .map(|value| value.cast_unsigned() ^ SIGN_BIT)
        .collect();
    sort_u64(&mut keys);
    keys.into_iter()
        .map(|key| (key ^ SIGN_BIT).cast_signed())
        .collect()
}

/// Sorts `numbers` ascending in [`f64::total_cmp`] order through
/// [`sort_u64`], on keys whose unsigned order is that order.
pub(crate) fn sort_f64(numbers: &mut [f64]) {
    let mut keys: Vec<u64> = numbers
        .iter()
        .map(|&number| total_order_key(number))
        .collect();
    sort_u64(&mut keys);
    for (number, key) in numbers.iter_mut().zip(keys) {
        *number = from_total_order_key(key);
    }
}

/// Positive numbers get the sign bit set, so they follow every negative
/// one; negative numbers get every bit flipped, so a larger magnitude sorts
/// first. This is the order of [`f64::total_cmp`].
const fn total_order_key(number: f64) -> u64 {
    let bits = number.to_bits();
    if bits & SIGN_BIT == 0 {
        bits | SIGN_BIT
    } else {
        !bits
    }
}

/// The number [`total_order_key`] made `key` from.
const fn from_total_order_key(key: u64) -> f64 {
    f64::from_bits(if key & SIGN_BIT == 0 {
        !key
    } else {
        key ^ SIGN_BIT
    })
}

/// The positions of `numbers` in ascending or descending order. Equal numbers,
/// `-0` and `0` among them, keep their order in both.
pub(crate) fn positions_by_number(numbers: &[f64], is_descending: bool) -> Vec<u32> {
    let mut packed: Vec<u128> = numbers
        .iter()
        .enumerate()
        .map(|(position, &number)| {
            let ascending = total_order_key(if number == 0.0 { 0.0 } else { number });
            let rank = if is_descending { !ascending } else { ascending };
            u128::from(rank) << 32 | u128::from(u32_from_usize(position))
        })
        .collect();
    sort_u128(&mut packed);

    packed.into_iter().map(key_index).collect()
}

#[inline(never)]
pub(crate) fn sort_indices_by(indices: &mut [u32], compare: &mut dyn FnMut(u32, u32) -> Ordering) {
    indices.sort_by(|&left, &right| compare(left, right));
}

/// A number's equality key: its bits, with `-0` folded into `0`, so equal
/// numbers share one key.
pub(crate) fn number_key(number: f64) -> u64 {
    if number == 0.0 {
        0
    } else {
        number.to_bits()
    }
}

/// The index a packed key carries in its low 32 bits.
pub(crate) const fn key_index(key: u128) -> u32 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "a packed key's low 32 bits are its last field; `as` keeps exactly those"
    )]
    let index = key as u32;
    index
}

/// Three 32-bit fields packed into one key, `high` first.
pub(crate) fn key96(high: u32, middle: u32, low: u32) -> u128 {
    u128::from(high) << 64 | u128::from(middle) << 32 | u128::from(low)
}

/// Sorts `items` by a 96-bit key, stably: packs `key << 32 | position`,
/// sorts the packed keys and moves the items into that order.
pub(crate) fn sort_by_key96<T>(items: &mut [T], key: impl Fn(&T) -> u128) {
    if items.len() < 2 {
        return;
    }
    let mut packed: Vec<u128> = items
        .iter()
        .enumerate()
        .map(|(position, item)| key(item) << 32 | u128::from(u32_from_usize(position)))
        .collect();
    sort_u128(&mut packed);
    let mut order: Vec<u32> = packed.into_iter().map(key_index).collect();
    permute(items, &mut order);
}

/// Moves `items[order[position]]` to `position` for every position, one
/// cycle of the permutation at a time. Marks each finished position in
/// `order`.
fn permute<T>(items: &mut [T], order: &mut [u32]) {
    for start in 0..items.len() {
        let mut current = start;
        loop {
            let source = usize_from_u32(order[current]);
            order[current] = u32_from_usize(current);
            if source == start || source == current {
                break;
            }
            items.swap(current, source);
            current = source;
        }
    }
}

/// Sorts cells in (sheet, row, col) order.
pub(crate) fn sort_cells_row_major(cells: &mut [AbsCellKey]) {
    let mut keys: Vec<u128> = cells
        .iter()
        .map(|cell| key96(cell.sheet.raw(), cell.row, cell.column))
        .collect();
    sort_u128(&mut keys);
    for (cell, key) in cells.iter_mut().zip(keys) {
        *cell = AbsCellKey {
            sheet: SheetHandle::from_raw(key_index(key >> 64)),
            row: key_index(key >> 32),
            column: key_index(key),
        };
    }
}

/// Sorts (cell, formula) pairs in (sheet, col, row, formula) order, in
/// place: the dependency index sorts every edge of a workbook here, so a
/// packed copy would add 16 bytes per edge to its peak memory.
#[inline(never)]
pub(crate) fn sort_cell_formulas_column_major(pairs: &mut [(AbsCellKey, FormulaId)]) {
    pairs.sort_unstable_by_key(|&(cell, formula)| (cell.sheet, cell.column, cell.row, formula));
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: usize = 500;
    const SEED: u64 = 0x5eed;
    const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
    /// Few distinct values per field, so many keys tie.
    const FIELD_VALUES: u32 = 4;

    struct Random(u64);

    impl Random {
        fn field(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(LCG_MULTIPLIER).wrapping_add(1);
            u32::try_from(self.0 >> 33).unwrap_or(0) % FIELD_VALUES
        }
    }

    #[test]
    fn cells_sort_row_major() {
        let mut random = Random(SEED);
        let mut cells: Vec<AbsCellKey> = (0..ITEMS)
            .map(|_| AbsCellKey {
                sheet: SheetHandle::from_raw(random.field()),
                row: random.field(),
                column: random.field(),
            })
            .collect();
        let mut expected = cells.clone();
        expected.sort_by_key(|cell| (cell.sheet, cell.row, cell.column));
        sort_cells_row_major(&mut cells);
        assert_eq!(cells, expected);
    }

    #[test]
    fn numbers_sort_in_total_order() {
        let mut numbers = vec![
            1.5,
            -0.0,
            f64::INFINITY,
            0.0,
            -1.5,
            f64::MIN_POSITIVE / 2.0,
            f64::NEG_INFINITY,
            -f64::MIN_POSITIVE / 2.0,
            1.5,
            f64::MAX,
            -f64::MAX,
        ];
        let mut expected = numbers.clone();
        expected.sort_by(f64::total_cmp);
        sort_f64(&mut numbers);
        let bits = |values: &[f64]| {
            values
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>()
        };
        assert_eq!(bits(&numbers), bits(&expected));
    }

    #[test]
    fn signed_values_sort_ascending() {
        let values = vec![3, i64::MIN, -1, 0, i64::MAX, -1, 45_000, 1];
        let mut expected = values.clone();
        expected.sort_unstable();
        assert_eq!(sort_i64(values), expected);
    }
}
