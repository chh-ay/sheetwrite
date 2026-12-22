//! Number conversions and integer division, the one home of `as` in the crate,
//! and the way Excel reads a decimal number from text.
//!
//! An `as` cast can truncate, wrap, drop a sign or round without saying so,
//! and the engine must never panic in release builds. Each function here
//! names what its conversion does with values that do not fit, so a caller
//! reads the rule at the call site and a reviewer checks it in one place.

use crate::types::FormulaError;

// `usize_from_u32` is lossless only while `usize` holds every `u32`. Both are
// 32 bits on wasm32 and `usize` is wider on native targets.
const _: () = assert!(
    usize::BITS >= u32::BITS,
    "usize must hold every u32 for usize_from_u32 to be lossless"
);

/// Widens a `u32` row, column, id or offset to an index. Lossless.
#[inline(always)]
pub(crate) const fn usize_from_u32(value: u32) -> usize {
    #[expect(
        clippy::as_conversions,
        reason = "the assertion above proves usize holds every u32; From is not const"
    )]
    let index = value as usize;
    index
}

/// Narrows a length or index to `u32`. A sheet, a string pool and a formula
/// store all stay under `u32::MAX` entries, so a larger value is a bug: debug
/// builds stop on it, and release builds saturate rather than wrap to a small
/// index. Free on wasm32, where both types are 32 bits.
#[inline(always)]
pub(crate) fn u32_from_usize(value: usize) -> u32 {
    debug_assert!(
        u32::try_from(value).is_ok(),
        "u32_from_usize: {value} does not fit in u32"
    );
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Splits a `u64` into its high and low `u32` halves, as packed by
/// `u64::from(high) << 32 | u64::from(low)`. Lossless.
#[inline(always)]
pub(crate) const fn u32_halves(value: u64) -> (u32, u32) {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "each half holds exactly 32 bits of the value"
    )]
    let halves = ((value >> u32::BITS) as u32, value as u32);
    halves
}

/// Narrows a small count or index, such as a pivot level or a table slot, to
/// `u16`. Callers keep these far below `u16::MAX`, so a larger value is a
/// bug: debug builds stop on it, and release builds saturate rather than
/// wrap.
#[inline(always)]
pub(crate) fn u16_from_usize(value: usize) -> u16 {
    debug_assert!(
        u16::try_from(value).is_ok(),
        "u16_from_usize: {value} does not fit in u16"
    );
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// Narrows a sheet column, which is below 16,384.
#[inline(always)]
pub(crate) fn u16_from_u32(value: u32) -> u16 {
    debug_assert!(
        u16::try_from(value).is_ok(),
        "u16_from_u32: {value} does not fit in u16"
    );
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// Widens a count or index to `f64`, as formulas return it. Lossless on
/// wasm32; on native targets a value above 2^53 rounds to the nearest `f64`,
/// which no sheet reaches.
#[inline(always)]
pub(crate) const fn f64_from_usize(value: usize) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "exact for every usize on wasm32; native counts stay far below 2^53"
    )]
    let number = value as f64;
    number
}

/// Widens a day serial or a whole number of days to `f64`: exact for every
/// value below 2^53, far past any date.
#[inline(always)]
pub(crate) const fn f64_from_i64(value: i64) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "day counts stay far below 2^53, where every i64 is exact"
    )]
    let number = value as f64;
    number
}

/// Excel's rule for a number argument that must be a whole number: drop the
/// fraction toward zero, and answer `#NUM!` for a value outside `i64`, an
/// infinity or NaN.
#[inline(always)]
pub(crate) fn excel_integer(number: f64) -> Result<i64, FormulaError> {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "the bounds are the nearest f64 values to i64's limits"
    )]
    let (minimum, maximum) = (i64::MIN as f64, i64::MAX as f64);
    if !number.is_finite() || number < minimum || number > maximum {
        return Err(FormulaError::Num);
    }
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the number is finite and inside i64's range, so `as` only drops the fraction"
    )]
    let integer = number.trunc() as i64;
    Ok(integer)
}

/// Excel keeps 15 significant digits of a number it reads from text or a
/// formula, and reads the digits after them as zeros (checked in Excel 16):
/// `0.30000000000000004` is 0.3 and `9007199254740993` is 9007199254740990.
const EXCEL_SIGNIFICANT_DIGITS: usize = 15;

/// Excel calculates with subnormal numbers flushed to zero and has no
/// negative zero: `=2^-1030`, `=1E-307/100` and `=-(2^-1074)` are 0 in
/// Excel 16, so such a result is 0 here too.
#[inline(always)]
pub(crate) const fn flush_subnormal(number: f64) -> f64 {
    if number.abs() < f64::MIN_POSITIVE {
        0.0
    } else {
        number
    }
}

/// A decimal number read as Excel reads it: 15 significant digits, the rest
/// zeros, and a subnormal result flushed to zero. `text` is Rust float syntax;
/// `None` when it is not. The result may be infinite or NaN (`inf`, `1E400`):
/// each caller decides what those mean. Only text with more than 15
/// significant digits allocates.
pub(crate) fn excel_decimal(text: &str) -> Option<f64> {
    excel_decimal_unflushed(text).map(flush_subnormal)
}

/// [`excel_decimal`] before a subnormal result is flushed, for a caller
/// that tells a tiny number from zero.
pub(crate) fn excel_decimal_unflushed(text: &str) -> Option<f64> {
    let parsed = match digits_past_fifteenth(text) {
        None => text.parse::<f64>(),
        Some(cut) => truncated_digits(text, cut).parse::<f64>(),
    };
    parsed.ok()
}

/// Where the 16th significant digit of `text`'s mantissa starts, if it has one.
fn digits_past_fifteenth(text: &str) -> Option<usize> {
    let mut significant = 0;
    for (index, byte) in text.bytes().enumerate() {
        let counts = match byte {
            b'1'..=b'9' => true,
            b'0' => significant > 0,
            b'e' | b'E' => return None,
            _ => false,
        };
        if counts {
            if significant == EXCEL_SIGNIFICANT_DIGITS {
                return Some(index);
            }
            significant += 1;
        }
    }
    None
}

/// `text` with every mantissa digit from byte `cut` on read as `0`.
#[cold]
#[inline(never)]
fn truncated_digits(text: &str, cut: usize) -> String {
    let mut in_mantissa = true;
    text.char_indices()
        .map(|(index, character)| {
            in_mantissa &= !matches!(character, 'e' | 'E');
            if in_mantissa && index >= cut && character.is_ascii_digit() {
                '0'
            } else {
                character
            }
        })
        .collect()
}

/// Unsigned division rounded down, as for a word index in a bitset.
/// The divisor must not be zero.
#[inline(always)]
pub(crate) const fn div_floor(dividend: usize, divisor: usize) -> usize {
    debug_assert!(divisor != 0, "div_floor: the divisor must not be zero");
    dividend.div_euclid(divisor)
}

/// The remainder that goes with [`div_floor`], as for a bit index in a word.
/// The divisor must not be zero.
#[inline(always)]
pub(crate) const fn rem_floor(dividend: usize, divisor: usize) -> usize {
    debug_assert!(divisor != 0, "rem_floor: the divisor must not be zero");
    dividend.rem_euclid(divisor)
}

/// Signed division rounded down, for a `dividend` that cannot be negative,
/// such as a day within a 400-year era or a count of days. On these
/// operands `/` already rounds down, so it skips the sign fix-up that
/// `div_euclid` adds to every date read and written.
#[inline(always)]
#[expect(
    clippy::integer_division,
    reason = "the dividend is non-negative and the divisor positive, so `/` rounds down; date formatting measured about 9% slower on the Linux gate with `div_euclid`"
)]
pub(crate) const fn div_floor_nonnegative(dividend: i64, divisor: i64) -> i64 {
    debug_assert!(
        dividend >= 0,
        "div_floor_nonnegative: the dividend must not be negative"
    );
    debug_assert!(
        divisor > 0,
        "div_floor_nonnegative: the divisor must be positive"
    );
    dividend / divisor
}

/// The remainder that goes with [`div_floor_nonnegative`].
#[inline(always)]
#[expect(
    clippy::modulo_arithmetic,
    reason = "the dividend is non-negative and the divisor positive, so `%` is the floor remainder"
)]
pub(crate) const fn rem_floor_nonnegative(dividend: i64, divisor: i64) -> i64 {
    debug_assert!(
        dividend >= 0,
        "rem_floor_nonnegative: the dividend must not be negative"
    );
    debug_assert!(
        divisor > 0,
        "rem_floor_nonnegative: the divisor must be positive"
    );
    dividend % divisor
}
