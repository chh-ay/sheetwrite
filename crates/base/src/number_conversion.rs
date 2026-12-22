//! The one home of `as`, which can truncate, wrap, drop a sign or round without
//! saying so. Each name says what happens to a value that doesn't fit; nothing
//! here panics in a release build.

use crate::CellError;

const _: () = assert!(
    usize::BITS >= u32::BITS,
    "usize must hold every u32 for usize_from_u32 to be lossless"
);

#[inline(always)]
#[must_use]
pub const fn usize_from_u32(value: u32) -> usize {
    #[expect(
        clippy::as_conversions,
        reason = "the assertion above proves usize holds every u32; From is not const"
    )]
    let index = value as usize;
    index
}

/// For lengths and indexes, which all stay below `u32::MAX`. A larger one is a
/// bug: it stops a debug build and saturates in release.
#[inline(always)]
#[must_use]
pub fn u32_from_usize(value: usize) -> u32 {
    debug_assert!(
        u32::try_from(value).is_ok(),
        "u32_from_usize: {value} does not fit in u32"
    );
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// The high half, then the low half.
#[inline(always)]
#[must_use]
pub const fn u32_halves(value: u64) -> (u32, u32) {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "each half holds exactly 32 bits of the value"
    )]
    let halves = ((value >> u32::BITS) as u32, value as u32);
    halves
}

/// For counts far below `u16::MAX`. A larger one is a bug: it stops a debug
/// build and saturates in release.
#[inline(always)]
#[must_use]
pub fn u16_from_usize(value: usize) -> u16 {
    debug_assert!(
        u16::try_from(value).is_ok(),
        "u16_from_usize: {value} does not fit in u16"
    );
    u16::try_from(value).unwrap_or(u16::MAX)
}

#[inline(always)]
#[must_use]
pub const fn f64_from_usize(value: usize) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "exact for every usize on wasm32; native counts stay far below 2^53"
    )]
    let number = value as f64;
    number
}

#[inline(always)]
#[must_use]
pub const fn f64_from_i64(value: i64) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "day counts stay far below 2^53, where every i64 is exact"
    )]
    let number = value as f64;
    number
}

/// Excel's rule for a whole-number argument: drop the fraction toward zero, and
/// `#NUM!` outside `i64`.
#[inline(always)]
pub fn excel_integer(number: f64) -> Result<i64, CellError> {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "the bounds are the nearest f64 values to i64's limits"
    )]
    let (minimum, maximum) = (i64::MIN as f64, i64::MAX as f64);
    if !number.is_finite() || number < minimum || number > maximum {
        return Err(CellError::Num);
    }
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the number is finite and inside i64's range, so `as` only drops the fraction"
    )]
    let integer = number.trunc() as i64;
    Ok(integer)
}

/// Excel reads the digits after these as zeros: `9007199254740993` is
/// 9007199254740990.
const EXCEL_SIGNIFICANT_DIGITS: usize = 15;

/// Excel has no subnormal numbers and no negative zero: `=1E-307/100` is 0.
#[inline(always)]
#[must_use]
pub const fn flush_subnormal(number: f64) -> f64 {
    if number.abs() < f64::MIN_POSITIVE {
        0.0
    } else {
        number
    }
}

/// Takes Rust's float syntax, so the result may be infinite or NaN (`inf`,
/// `1E400`). Allocates only for more than 15 significant digits.
#[inline]
#[must_use]
pub fn excel_decimal(text: &str) -> Option<f64> {
    excel_decimal_unflushed(text).map(flush_subnormal)
}

/// [`excel_decimal`] before a subnormal result is flushed, for a caller
/// that tells a tiny number from zero.
#[must_use]
pub fn excel_decimal_unflushed(text: &str) -> Option<f64> {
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
#[must_use]
pub const fn div_floor(dividend: usize, divisor: usize) -> usize {
    debug_assert!(divisor != 0, "div_floor: the divisor must not be zero");
    dividend.div_euclid(divisor)
}

/// The remainder that goes with [`div_floor`], as for a bit index in a word.
/// The divisor must not be zero.
#[inline(always)]
#[must_use]
pub const fn rem_floor(dividend: usize, divisor: usize) -> usize {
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
#[must_use]
pub const fn div_floor_nonnegative(dividend: i64, divisor: i64) -> i64 {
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
#[must_use]
pub const fn rem_floor_nonnegative(dividend: i64, divisor: i64) -> i64 {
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
