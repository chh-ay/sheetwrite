//! The one home of `as`, which can truncate, wrap, drop a sign or round without
//! saying so. Each function says what happens to a value that doesn't fit.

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
pub fn u16_from_u32(value: u32) -> u16 {
    debug_assert!(
        u16::try_from(value).is_ok(),
        "u16_from_u32: {value} does not fit in u16"
    );
    u16::try_from(value).unwrap_or(u16::MAX)
}

/// For counts far below `i32::MAX`. A larger one is a bug: it stops a debug
/// build and saturates in release.
#[inline(always)]
#[must_use]
pub fn i32_from_usize(value: usize) -> i32 {
    debug_assert!(
        i32::try_from(value).is_ok(),
        "i32_from_usize: {value} does not fit in i32"
    );
    i32::try_from(value).unwrap_or(i32::MAX)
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

/// The count that [`f64_from_usize`] made a number of.
#[inline(always)]
#[must_use]
pub const fn usize_from_f64(number: f64) -> usize {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a count is whole and not negative"
    )]
    let count = number as usize;
    count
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

/// Widens a `u64` to the `f64` that Power Query M numbers are. Exact up to
/// 2^53; a larger value rounds to the nearest `f64`, as M itself stores it.
#[inline(always)]
#[must_use]
pub const fn f64_from_u64(value: u64) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "M numbers are doubles, so a value above 2^53 rounds as M rounds it"
    )]
    let number = value as f64;
    number
}

#[must_use]
pub fn u64_from_usize(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Narrows a size in a file to a length in memory, saturating.
#[must_use]
pub fn usize_from_u64(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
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

/// The divisor must not be zero.
#[inline(always)]
#[must_use]
pub const fn div_floor(dividend: usize, divisor: usize) -> usize {
    debug_assert!(divisor != 0, "div_floor: the divisor must not be zero");
    dividend.div_euclid(divisor)
}

/// The divisor must not be zero.
#[inline(always)]
#[must_use]
pub const fn rem_floor(dividend: usize, divisor: usize) -> usize {
    debug_assert!(divisor != 0, "rem_floor: the divisor must not be zero");
    dividend.rem_euclid(divisor)
}

/// Signed division rounded down, for a `dividend` that cannot be negative. `/` already rounds
/// down on these operands, so dates skip the sign fix-up that `div_euclid` adds.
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
