//! Arguments that Excel reads as a whole number when a calculation leaves them
//! a hair below it, such as the 2.9999999999999996 of `LEFT(A1,0.3/0.1)`.
//!
//! Positions, sizes and codes of about sixty arguments are read this way
//! (Excel 16.0.20625, every number argument of every function tried beside a
//! whole number). The others cut the fraction off, however small the gap: the
//! numbers of `MID`, `REPT`, `CHOOSE`, `OFFSET`, `ROUNDDOWN` and `EDATE` do.

use super::functions::{number_arg_inline, FuncAccumulator};
use super::lookup::integer_arg;
use super::value::number_from_value;
use crate::convert::{excel_integer, f64_from_i64};
use crate::types::{FormulaError, Value};

/// How far below a whole number Excel still takes a number as that one.
const SHORT_OF_WHOLE: f64 = 1.0 / 4_194_304.0;
/// The same for zero.
const SHORT_OF_ZERO: f64 = 1.0 / 8_388_608.0;

/// `number` rounded down, so -0.5 is -1, but a sum such as 2.9999999 is 3.
pub(super) fn almost_whole(number: f64) -> f64 {
    let below = number.floor();
    let above = below + 1.0;
    let forgiven = if above == 0.0 {
        SHORT_OF_ZERO
    } else {
        SHORT_OF_WHOLE
    };
    if above - number < forgiven {
        above
    } else {
        below
    }
}

/// The decimal places of ROUND, FIXED and DOLLAR: like [`almost_whole`], but a
/// negative number is cut towards zero.
pub(super) fn almost_whole_places(number: f64) -> f64 {
    if number < 0.0 {
        number.trunc()
    } else {
        almost_whole(number)
    }
}

/// A position, a size or a code, read by [`almost_whole`].
pub(super) fn position_from(value: &Value) -> Result<i32, FormulaError> {
    integer_arg(&Value::Number(almost_whole(number_from_value(value)?)))
}

/// Argument `index` of a call, read as [`position_from`] does. Inlined for the
/// function families, as [`number_arg_inline`] is.
#[inline(always)]
pub(super) fn position_arg(
    values: &FuncAccumulator,
    index: usize,
    default: Option<i64>,
) -> Result<i64, FormulaError> {
    let number = number_arg_inline(values, index, default.map(f64_from_i64))?;
    excel_integer(almost_whole(number))
}
