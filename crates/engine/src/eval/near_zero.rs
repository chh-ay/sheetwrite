//! Excel's rule for a sum of which almost nothing is left: `=0.5-0.4-0.1` is
//! 0, although doubles leave -2.8E-17.
//!
//! The result is 0 when its binary exponent is at least 50 below that of the
//! left operand. Excel applies this to the operator that a formula applies last
//! ([`Op::LastAdd`](crate::calc::Op::LastAdd)) and to the last number that SUM,
//! AVERAGE, AVERAGEA, SUBTOTAL and AGGREGATE add. Other operators and functions
//! such as SUMIF and SUMPRODUCT keep what is left (Excel 16.0.20625).

use crate::types::{FormulaError, Value};

/// How many powers of two the result lies below the left operand to become 0.
const LOST_EXPONENTS: u64 = 50;

const MANTISSA_BITS: u32 = f64::MANTISSA_DIGITS - 1;
const EXPONENT_MASK: u64 = 0x7FF;

#[inline(always)]
const fn exponent(number: f64) -> u64 {
    (number.to_bits() >> MANTISSA_BITS) & EXPONENT_MASK
}

/// `sum`, the result of adding a number to `left` or taking one from it, or 0
/// when almost nothing of `left` remains.
#[inline(always)]
const fn remainder(left: f64, sum: f64) -> f64 {
    if exponent(left) >= exponent(sum) + LOST_EXPONENTS {
        0.0
    } else {
        sum
    }
}

/// The value of a formula's last addition. Unlike a product, a sum keeps a
/// subnormal number.
#[inline(always)]
pub(super) const fn last_sum(left: f64, sum: f64) -> Value {
    if sum.is_finite() {
        Value::Number(remainder(left, sum))
    } else {
        Value::Error(FormulaError::Num)
    }
}

/// The total of a function whose last added number is `last`.
///
/// The sum before that number is `total - last`. Where the result can become
/// 0, the two nearly cancel, and then the subtraction is exact.
#[inline]
pub(super) const fn total(total: f64, last: f64) -> f64 {
    remainder(total - last, total)
}
