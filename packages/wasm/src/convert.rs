//! Number conversions and integer division, the one home of `as` in the crate.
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
/// store all stay under `u32::MAX` entries, so a larger value is a bug.
/// On wasm32 both types are 32 bits and this is a plain move; on wider
/// targets debug builds stop on a value past `u32::MAX` and release builds
/// saturate rather than wrap to a small index.
#[cfg(target_pointer_width = "32")]
#[inline(always)]
pub(crate) const fn u32_from_usize(value: usize) -> u32 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "usize is 32 bits on this target, so every value fits"
    )]
    let narrow = value as u32;
    narrow
}

/// Narrows a length or index to `u32`; see the 32-bit version for the rule.
#[cfg(not(target_pointer_width = "32"))]
#[inline(always)]
pub(crate) const fn u32_from_usize(value: usize) -> u32 {
    debug_assert!(
        value <= usize_from_u32(u32::MAX),
        "u32_from_usize: the value does not fit in u32"
    );
    if value > usize_from_u32(u32::MAX) {
        return u32::MAX;
    }
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "the value was just checked to fit in u32; TryFrom is not const"
    )]
    let narrow = value as u32;
    narrow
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

// `u64_from_usize` and `u128_from_usize` are lossless only while `usize` is
// at most 64 bits wide, and `isize_from_i32` only while `isize` holds every
// `i32`. Both hold on wasm32 and on 64-bit native targets.
const _: () = assert!(
    usize::BITS <= u64::BITS,
    "u64 must hold every usize for u64_from_usize to be lossless"
);
const _: () = assert!(
    isize::BITS >= i32::BITS,
    "isize must hold every i32 for isize_from_i32 to be lossless"
);

/// Widens a length or index to `u64`, as for a hash or a byte count. Lossless.
#[inline(always)]
pub(crate) const fn u64_from_usize(value: usize) -> u64 {
    #[expect(
        clippy::as_conversions,
        reason = "the assertion above proves u64 holds every usize; From is not implemented"
    )]
    let wide = value as u64;
    wide
}

/// Widens a length or index to `u128`, as for an overflow-free product. Lossless.
#[inline(always)]
pub(crate) const fn u128_from_usize(value: usize) -> u128 {
    #[expect(
        clippy::as_conversions,
        reason = "the assertion above proves usize is at most 64 bits; From is not implemented"
    )]
    let wide = value as u128;
    wide
}

/// Widens an `i32` offset to `isize`, as for pointer-sized arithmetic. Lossless.
#[inline(always)]
pub(crate) const fn isize_from_i32(value: i32) -> isize {
    #[expect(
        clippy::as_conversions,
        reason = "the assertion above proves isize holds every i32; From is not implemented"
    )]
    let wide = value as isize;
    wide
}

/// Converts a length or index to `i64`, as for date and offset arithmetic.
/// On wasm32 every `usize` fits and this is a plain widening; on wider
/// targets a value above `i64::MAX` is a bug: debug builds stop on it,
/// release builds saturate.
#[cfg(target_pointer_width = "32")]
#[inline(always)]
pub(crate) const fn i64_from_usize(value: usize) -> i64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_wrap,
        reason = "usize is 32 bits on this target, so i64 holds every value; From is not implemented"
    )]
    let wide = value as i64;
    wide
}

/// Converts a length or index to `i64`; see the 32-bit version for the rule.
#[cfg(not(target_pointer_width = "32"))]
#[inline(always)]
pub(crate) fn i64_from_usize(value: usize) -> i64 {
    debug_assert!(
        i64::try_from(value).is_ok(),
        "i64_from_usize: {value} does not fit in i64"
    );
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Converts an `i64` to the nearest `f64`. Exact up to 2^53 in magnitude;
/// beyond that it rounds to the nearest representable value, ties to even.
#[inline(always)]
pub(crate) const fn f64_nearest_from_i64(value: i64) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "rounding to the nearest f64 is this function's stated rule"
    )]
    let number = value as f64;
    number
}

/// Converts a `u64` to the nearest `f64`. Exact up to 2^53; beyond that it
/// rounds to the nearest representable value, ties to even.
#[inline(always)]
pub(crate) const fn f64_nearest_from_u64(value: u64) -> f64 {
    #[expect(
        clippy::as_conversions,
        clippy::cast_precision_loss,
        reason = "rounding to the nearest f64 is this function's stated rule"
    )]
    let number = value as f64;
    number
}

/// Defines a float-to-integer conversion with one stated rule: drop the
/// fraction toward zero, clamp values beyond the target's range to its
/// minimum or maximum, and give 0 for NaN. Use [`excel_integer`] where a
/// formula argument out of range must answer `#NUM!` instead.
macro_rules! saturating_from_f64 {
    ($($name:ident -> $target:ty: $($lint:ident),+;)+) => {$(
        #[doc = concat!("Converts a float to `", stringify!($target), "`: drops the fraction toward zero, clamps out-of-range values to the nearest bound, and gives 0 for NaN.")]
        #[inline(always)]
        pub(crate) const fn $name(number: f64) -> $target {
            #[expect(
                $(clippy::$lint,)+
                reason = "`as` from a float truncates toward zero, saturates and maps NaN to 0, which is this function's stated rule"
            )]
            let integer = number as $target;
            integer
        }
    )+};
}

saturating_from_f64! {
    i32_saturating_from_f64 -> i32: cast_possible_truncation;
    i64_saturating_from_f64 -> i64: cast_possible_truncation;
    u8_saturating_from_f64 -> u8: cast_possible_truncation, cast_sign_loss;
    u32_saturating_from_f64 -> u32: cast_possible_truncation, cast_sign_loss;
    u64_saturating_from_f64 -> u64: cast_possible_truncation, cast_sign_loss;
    usize_saturating_from_f64 -> usize: cast_possible_truncation, cast_sign_loss;
}
