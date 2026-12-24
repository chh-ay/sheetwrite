//! Bounded math, rounding, and numeric aggregation functions.

use crate::calc::Func;
use crate::convert::excel_integer;
use crate::row_visibility::SkippedRows;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::almost_whole::almost_whole_places;
use super::functions::{integer_arg, number_arg, require_arity, FuncAccumulator};
use super::near_zero;
use super::number_format::{self, round_decimal, Rounding};
use super::value::{aggregate_number, whole_number_operand};

pub(super) mod numerals;
pub(super) mod trigonometry;

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
)]
pub(super) fn apply(func: Func, values: &FuncAccumulator) -> Option<EvalResult> {
    let result = match func {
        Func::Abs => unary(values, |value| Ok(value.abs())),
        Func::Sqrt => unary(values, excel_sqrt),
        Func::Round => round(values, Rounding::Nearest),
        Func::RoundUp => round(values, Rounding::Away),
        Func::RoundDown => round(values, Rounding::Toward),
        Func::Mod => binary(values, excel_mod),
        Func::Power => binary(values, excel_power),
        Func::Floor => significance(values, f64::floor, Err(FormulaError::DivZero)),
        Func::Ceiling => significance(values, f64::ceil, Ok(0.0)),
        Func::Int => unary(
            values,
            |value| Ok(number_format::significant(value).floor()),
        ),
        Func::Trunc => trunc(values),
        Func::Sign => unary(values, excel_sign),
        Func::Pi => require_arity(values, 0, 0)
            .map_or_else(Value::Error, |_| Value::number(std::f64::consts::PI)),
        Func::Product => product(values),
        Func::SumProduct => sum_product(values),
        Func::Exp => unary(values, |value| finite(value.exp())),
        Func::Ln => unary(values, excel_ln),
        Func::Log => log(values),
        Func::Log10 => unary(values, excel_log10),
        Func::MRound => binary(values, excel_mround),
        Func::Even => parity_round(values, 2, false),
        Func::Odd => parity_round(values, 2, true),
        Func::Quotient => binary(values, excel_quotient),
        Func::Gcd => gcd_lcm(values, false),
        Func::Lcm => gcd_lcm(values, true),
        Func::IsEven | Func::IsOdd => parity(values, func == Func::IsOdd),
        Func::CeilingPrecise | Func::IsoCeiling => precise(values, f64::ceil),
        Func::FloorPrecise => precise(values, f64::floor),
        _ => return None,
    };
    Some(result)
}

/// SQRT: `#NUM!` for a negative number.
fn excel_sqrt(value: f64) -> Result<f64, FormulaError> {
    if value < 0.0 {
        Err(FormulaError::Num)
    } else {
        Ok(value.sqrt())
    }
}

/// MOD refuses quotients from here on (Excel 16.0.20625).
const MOD_QUOTIENT_LIMIT: f64 = 1.1259e12;

/// MOD: the exact remainder with the divisor's sign, so `MOD(7,0.7)` is
/// 4.4E-16, the part that 0.7 lacks as a double. `#DIV/0!` for a zero divisor.
#[expect(
    clippy::modulo_arithmetic,
    reason = "`%` rounds nothing; the steps after it give the divisor's sign"
)]
fn excel_mod(number: f64, divisor: f64) -> Result<f64, FormulaError> {
    if divisor == 0.0 {
        return Err(FormulaError::DivZero);
    }
    if (number / divisor).abs() >= MOD_QUOTIENT_LIMIT {
        return Err(FormulaError::Num);
    }

    let remainder = number % divisor;
    if remainder == 0.0 || (remainder < 0.0) == (divisor < 0.0) {
        return Ok(remainder);
    }
    // A tiny remainder of the other sign rounds up to the whole divisor.
    let moved = remainder + divisor;
    Ok(if moved == divisor { 0.0 } else { moved })
}

/// The largest whole exponent that [`excel_power_of`] multiplies out.
const LARGEST_MULTIPLIED_EXPONENT: f64 = (u32::MAX - 1) as f64;

/// Excel refuses the roots of a negative base from here on. It takes the
/// 999,999,999th; where between them the limit lies isn't recorded.
const NEGATIVE_BASE_ROOT_LIMIT: f64 = i32::MAX as f64;

/// POWER and `^`: zero to the power of zero is `#NUM!`, and to a negative power
/// `#DIV/0!`.
#[inline(never)]
pub(super) fn excel_power(base: f64, exponent: f64) -> Result<f64, FormulaError> {
    // The most common power, with the same bits as the steps below.
    if exponent == 2.0 {
        return finite(base * base);
    }

    if base != 0.0 {
        return finite(excel_power_of(base, exponent));
    }

    if exponent > 0.0 {
        Ok(0.0)
    } else if exponent < 0.0 {
        Err(FormulaError::DivZero)
    } else {
        Err(FormulaError::Num)
    }
}

/// `base`, which isn't 0, to `exponent`, with the bits of Excel (verified in
/// Excel 16.0.20625). A negative exponent gives the inverse of the positive one.
/// Not a number for a negative base unless the exponent names an odd root.
pub(super) fn excel_power_of(base: f64, exponent: f64) -> f64 {
    let size = exponent.abs();
    let power = if size.fract() == 0.0 && size <= LARGEST_MULTIPLIED_EXPONENT {
        whole_power(base, size as u32)
    } else if base > 0.0 {
        fractional_power(base, size)
    } else if is_odd_root(size) {
        -fractional_power(-base, size)
    } else {
        f64::NAN
    };

    if exponent < 0.0 {
        power.recip()
    } else {
        power
    }
}

/// Multiplied out by repeated squaring, but the powers of 10 are exact.
fn whole_power(base: f64, exponent: u32) -> f64 {
    if base == 10.0 {
        return base.powf(f64::from(exponent));
    }

    let mut left = exponent;
    let mut square = base;
    let mut power = 1.0;
    while left != 0 {
        if left & 1 == 1 {
            power *= square;
        }
        square *= square;
        left >>= 1;
    }
    power
}

/// Through the logarithm, except for the square root.
fn fractional_power(base: f64, exponent: f64) -> f64 {
    if exponent == 0.5 {
        base.sqrt()
    } else {
        (exponent * base.ln()).exp()
    }
}

/// Whether `exponent` is the inverse of an odd whole number, as 1/3 is and 2/3
/// isn't. The inverse is read at 15 significant digits, so 0.333333333333333 is
/// 1/3.
fn is_odd_root(exponent: f64) -> bool {
    let root = number_format::significant(exponent.recip()).abs();
    root.rem_euclid(2.0) == 1.0 && root < NEGATIVE_BASE_ROOT_LIMIT
}

/// SIGN: 1, -1 or 0.
fn excel_sign(value: f64) -> Result<f64, FormulaError> {
    Ok(if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    })
}

/// LN: `#NUM!` for zero or a negative number.
fn excel_ln(value: f64) -> Result<f64, FormulaError> {
    if value <= 0.0 {
        Err(FormulaError::Num)
    } else {
        finite(value.ln())
    }
}

/// LOG10: `#NUM!` for zero or a negative number.
fn excel_log10(value: f64) -> Result<f64, FormulaError> {
    if value <= 0.0 {
        Err(FormulaError::Num)
    } else {
        finite(value.log10())
    }
}

/// `number` at 15 significant digits if it has a fraction, so that
/// 2.999999999999999 is 3. Larger whole numbers keep their last digits.
fn without_rounding_error(number: f64) -> f64 {
    if number.fract() == 0.0 {
        number
    } else {
        number_format::significant(number)
    }
}

/// MROUND: 0 when either argument is 0, and `#NUM!` when their signs differ
/// or the quotient overflows (`MROUND(9E307,1E-300)` in Excel 16).
fn excel_mround(number: f64, multiple: f64) -> Result<f64, FormulaError> {
    if number == 0.0 || multiple == 0.0 {
        return Ok(0.0);
    }
    if number.is_sign_negative() != multiple.is_sign_negative() {
        return Err(FormulaError::Num);
    }
    let multiples = without_rounding_error(finite(number / multiple)?).round();
    finite(multiples * multiple)
}

/// QUOTIENT: the integer part of the division, `#DIV/0!` for a zero
/// denominator.
fn excel_quotient(numerator: f64, denominator: f64) -> Result<f64, FormulaError> {
    if denominator == 0.0 {
        Err(FormulaError::DivZero)
    } else {
        finite((numerator / denominator).trunc())
    }
}

fn unary(
    values: &FuncAccumulator,
    operation: impl FnOnce(f64) -> Result<f64, FormulaError>,
) -> Value {
    if let Err(error) = require_arity(values, 1, 1) {
        return Value::Error(error);
    }
    match number_arg(values, 0, None).and_then(operation) {
        Ok(value) => Value::number(value),
        Err(error) => Value::Error(error),
    }
}

fn binary(
    values: &FuncAccumulator,
    operation: impl FnOnce(f64, f64) -> Result<f64, FormulaError>,
) -> Value {
    binary_numbers(values, operation).map_or_else(Value::Error, Value::number)
}

fn finite(value: f64) -> Result<f64, FormulaError> {
    value.is_finite().then_some(value).ok_or(FormulaError::Num)
}

/// The decimal places ROUND accepts; beyond them a double has no digits left.
const ROUND_PLACES: std::ops::RangeInclusive<i64> = -308..=308;

/// ROUND, ROUNDUP and ROUNDDOWN round the decimal value Excel shows, so
/// `ROUND(1.005,2)` is 1.01 although the double is just below 1.005.
fn round(values: &FuncAccumulator, rounding: Rounding) -> Value {
    let result = require_arity(values, 2, 2).and_then(|_| {
        let number = number_arg(values, 0, None)?;
        let places = excel_integer(match rounding {
            Rounding::Nearest => almost_whole_places(number_arg(values, 1, None)?),
            Rounding::Away | Rounding::Toward => number_arg(values, 1, None)?,
        })?;
        if !ROUND_PLACES.contains(&places) {
            return Err(FormulaError::Num);
        }
        finite(round_decimal(number, places as i32, rounding))
    });
    result.map_or_else(Value::Error, Value::number)
}

/// The multiple of `significance` that `operation` rounds `number` to. The
/// quotient is read at 15 significant digits, so `FLOOR(0.3,0.1)` sees exactly
/// 3 multiples rather than 2.9999999999999996.
pub(super) fn nearby_multiple(number: f64, significance: f64, operation: fn(f64) -> f64) -> f64 {
    let multiples = operation(number_format::significant(number / significance));
    number_format::significant(multiples * significance)
}

/// FLOOR and CEILING: a multiple of `significance`. A positive number with a
/// negative significance is `#NUM!`; `zero_significance` is the result for a
/// zero significance.
fn significance(
    values: &FuncAccumulator,
    operation: fn(f64) -> f64,
    zero_significance: Result<f64, FormulaError>,
) -> Value {
    let result = binary_numbers(values, |number, significance| {
        if significance == 0.0 {
            return zero_significance;
        }
        if number > 0.0 && significance < 0.0 {
            return Err(FormulaError::Num);
        }
        finite(nearby_multiple(number, significance, operation))
    });
    result.map_or_else(Value::Error, Value::number)
}

/// ISEVEN and ISODD test the truncated number. A logical value is
/// `#VALUE!`, as in Excel.
fn parity(values: &FuncAccumulator, is_odd: bool) -> Value {
    let result = require_arity(values, 1, 1).and_then(|_| {
        if matches!(values.arg_value(0), Some(Value::Bool(_))) {
            return Err(FormulaError::Value);
        }

        let number = without_rounding_error(number_arg(values, 0, None)?).trunc();

        Ok((number.rem_euclid(2.0) != 0.0) == is_odd)
    });

    result.map_or_else(Value::Error, Value::Bool)
}

/// CEILING.PRECISE, ISO.CEILING and FLOOR.PRECISE round up or down to a
/// multiple of the absolute significance, whatever the signs. Significance
/// defaults to 1, and a zero significance gives 0.
fn precise(values: &FuncAccumulator, operation: fn(f64) -> f64) -> Value {
    let result = require_arity(values, 1, 2).and_then(|_| {
        let number = number_arg(values, 0, None)?;
        let significance = number_arg(values, 1, Some(1.0))?.abs();

        if significance == 0.0 {
            return Ok(0.0);
        }

        // Adding zero turns a negative zero, such as the ceiling of -0.5,
        // into 0.
        finite(nearby_multiple(number, significance, operation) + 0.0)
    });

    result.map_or_else(Value::Error, Value::number)
}

/// `operation` on the two number arguments of a function that takes exactly two.
fn binary_numbers<T>(
    values: &FuncAccumulator,
    operation: impl FnOnce(f64, f64) -> FormulaResult<T>,
) -> FormulaResult<T> {
    require_arity(values, 2, 2)?;
    operation(number_arg(values, 0, None)?, number_arg(values, 1, None)?)
}

/// TRUNC: ROUNDDOWN with 0 as the usual number of places.
fn trunc(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 1, 2) {
        return Value::Error(error);
    }
    let number = match number_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let digits = match integer_arg(values, 1, Some(0)) {
        Ok(value) if ROUND_PLACES.contains(&value) => value as i32,
        Ok(_) => return Value::Error(FormulaError::Num),
        Err(error) => return Value::Error(error),
    };
    Value::number(round_decimal(number, digits, Rounding::Toward))
}

fn product(values: &FuncAccumulator) -> Value {
    if values.arg_count() == 0 {
        return Value::Error(FormulaError::Value);
    }
    let mut product = 1.0;
    let mut count = 0usize;
    for entry in values.entries() {
        // Unlike the other lists, Excel skips an empty argument here.
        if entry.is_empty_argument() {
            continue;
        }

        match aggregate_number(&entry.value, entry.from_range) {
            Ok(Some(number)) => {
                product *= number;
                count += 1;
                if !product.is_finite() {
                    return Value::Error(FormulaError::Num);
                }
            }
            Ok(None) => {}
            Err(error) => return Value::Error(error),
        }
    }
    Value::number(if count == 0 { 0.0 } else { product })
}

fn sum_product(values: &FuncAccumulator) -> Value {
    let Some(first) = values.arg(0) else {
        return Value::Error(FormulaError::Value);
    };
    let Some(shape) = values.arg_shape(0) else {
        return Value::Error(FormulaError::Value);
    };
    let length = first.len();
    if length == 0 {
        return Value::Error(FormulaError::Value);
    }
    for argument in 1..values.arg_count() {
        if values.arg_shape(argument) != Some(shape) {
            return Value::Error(FormulaError::Value);
        }
    }
    // An empty cell given alone is #VALUE!, while an empty cell inside a
    // larger range counts as 0: `SUMPRODUCT(A1)` of an empty A1 is #VALUE!
    // (verified in Excel 16.0.20625).
    if shape == (1, 1) && (0..values.arg_count()).any(|argument| is_empty_value(values, argument)) {
        return Value::Error(FormulaError::Value);
    }

    let mut total = 0.0;
    for item in 0..length {
        let mut product = 1.0;
        for argument in 0..values.arg_count() {
            let Some(argument_values) = values.arg(argument) else {
                return Value::Error(FormulaError::Value);
            };
            let entry = &argument_values[item];
            // Every entry that is not a number counts as 0, a text or
            // logical value given directly too: `SUMPRODUCT("2",3)` is 0
            // (verified in Excel 16.0.20625).
            let number = match aggregate_number(&entry.value, true) {
                Ok(Some(number)) => number,
                Ok(None) => 0.0,
                Err(error) => return Value::Error(error),
            };
            product *= number;
            if !product.is_finite() {
                return Value::Error(FormulaError::Num);
            }
        }
        total += product;
        if !total.is_finite() {
            return Value::Error(FormulaError::Num);
        }
    }
    Value::number(total)
}

/// Whether the argument at `index` holds one empty value.
fn is_empty_value(values: &FuncAccumulator, index: usize) -> bool {
    values
        .arg(index)
        .is_some_and(|entries| matches!(entries, [entry] if matches!(entry.value, Value::Blank)))
}

fn log(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 1, 2) {
        return Value::Error(error);
    }
    let number = match number_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let base = match number_arg(values, 1, Some(10.0)) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    if number <= 0.0 || base <= 0.0 || base == 1.0 {
        Value::Error(FormulaError::Num)
    } else {
        Value::number(number.log(base))
    }
}

fn parity_round(values: &FuncAccumulator, divisor: i64, odd: bool) -> Value {
    if let Err(error) = require_arity(values, 1, 1) {
        return Value::Error(error);
    }
    let number = match number_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    if number < i64::MIN as f64 || number >= -(i64::MIN as f64) {
        return Value::Error(FormulaError::Num);
    }
    let mut integer = if number < 0.0 {
        number.floor() as i64
    } else {
        number.ceil() as i64
    };
    let remainder = integer.rem_euclid(divisor);
    let wanted = if odd { 1 } else { 0 };
    if remainder != wanted {
        let adjustment = if number < 0.0 {
            -((remainder - wanted).rem_euclid(divisor))
        } else {
            (wanted - remainder).rem_euclid(divisor)
        };
        integer = match integer.checked_add(adjustment) {
            Some(value) => value,
            None => return Value::Error(FormulaError::Num),
        };
    }
    Value::number(integer as f64)
}

fn gcd_lcm(values: &FuncAccumulator, lcm: bool) -> Value {
    if values.arg_count() == 0 {
        return Value::Error(FormulaError::Value);
    }
    let mut result = if lcm { 1u64 } else { 0u64 };
    let mut found = false;
    for entry in values.entries() {
        let number = match whole_number_operand(&entry.value) {
            Ok(Some(number)) => number,
            Ok(None) => continue,
            Err(error) => return Value::Error(error),
        };
        if number < 0.0 || number >= u64::MAX as f64 {
            return Value::Error(FormulaError::Num);
        }
        let value = number.trunc() as u64;
        found = true;
        if lcm {
            if value == 0 {
                result = 0;
                continue;
            }
            let divisor = gcd(result, value);
            result = match result
                .checked_div(divisor)
                .and_then(|part| part.checked_mul(value))
            {
                Some(multiple) => multiple,
                None => return Value::Error(FormulaError::Num),
            };
        } else {
            result = gcd(result, value);
        }
    }
    Value::number(if found { result as f64 } else { 0.0 })
}

const fn gcd(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

/// SUBTOTAL's function (1 to 11) and the hidden rows it skips, or the error
/// of a code that names neither.
pub(super) type SubtotalCode = Result<(i64, SkippedRows), FormulaError>;

/// SUBTOTAL's running result for one function, fed the counted values in
/// order. The fold keeps the first error that reading a number gives,
/// ignores the values after it, and finishes with that error. The caller
/// goes on reading, so an error cell in a later argument still wins: it
/// stops the evaluation as soon as it is read.
pub(super) struct SubtotalFold {
    function: i64,
    count: usize,
    aggregate: f64,
    /// The number added last, which [`near_zero::total`] asks for.
    last: f64,
    mean: f64,
    squared_deviations: f64,
    error: Option<FormulaError>,
}

impl SubtotalFold {
    /// The fold for SUBTOTAL `function`, 1 to 11.
    pub(super) const fn new(function: i64) -> Self {
        Self {
            function,
            count: 0,
            aggregate: match function {
                4 => f64::NEG_INFINITY,
                5 => f64::INFINITY,
                6 => 1.0,
                _ => 0.0,
            },
            last: 0.0,
            mean: 0.0,
            squared_deviations: 0.0,
            error: None,
        }
    }

    /// A reference cell holding `number`, without building a value.
    #[inline]
    pub(super) fn push_number(&mut self, number: f64) {
        if self.error.is_some() {
            return;
        }
        match self.function {
            2 | 3 if number.is_finite() || self.function == 3 => self.count += 1,
            2 => self.error = Some(FormulaError::Num),
            _ if number.is_finite() => self.add(number),
            _ => self.error = Some(FormulaError::Num),
        }
    }

    /// A reference cell holding text or a logical value, which only
    /// SUBTOTAL 3 (COUNTA) counts.
    #[inline]
    pub(super) const fn push_other(&mut self) {
        if self.error.is_none() && self.function == 3 {
            self.count += 1;
        }
    }

    /// A reference cell holding `error`. SUBTOTAL 2 (COUNT) skips it and 3
    /// (COUNTA) counts it, as COUNT and COUNTA do; any other function
    /// returns it.
    pub(super) const fn push_error(&mut self, error: FormulaError) -> Result<(), FormulaError> {
        match self.function {
            2 => Ok(()),
            3 => {
                self.push_other();
                Ok(())
            }
            _ => Err(error),
        }
    }

    fn add(&mut self, number: f64) {
        self.count += 1;
        match self.function {
            4 => self.aggregate = self.aggregate.max(number),
            5 => self.aggregate = self.aggregate.min(number),
            6 => self.aggregate *= number,
            7 | 8 | 10 | 11 => {
                let delta = number - self.mean;
                self.mean += delta / self.count as f64;
                self.squared_deviations += delta * (number - self.mean);
            }
            _ => {
                self.aggregate += number;
                self.last = number;
            }
        }
        let selected = match self.function {
            7 | 8 | 10 | 11 => self.squared_deviations,
            _ => self.aggregate,
        };
        if !selected.is_finite() {
            self.error = Some(FormulaError::Num);
        }
    }

    pub(super) fn finish(&self) -> Value {
        if let Some(error) = self.error {
            return Value::Error(error);
        }
        match self.function {
            1 if self.count == 0 => Value::Error(FormulaError::DivZero),
            1 => Value::number(near_zero::total(self.aggregate, self.last) / self.count as f64),
            9 => Value::number(near_zero::total(self.aggregate, self.last)),
            2 | 3 => Value::number(self.count as f64),
            7 | 8 | 10 | 11 => {
                let sample = matches!(self.function, 7 | 10);
                let divisor = self.count.saturating_sub(usize::from(sample));
                if divisor == 0 {
                    return Value::Error(FormulaError::DivZero);
                }
                let variance = self.squared_deviations / divisor as f64;
                Value::number(if matches!(self.function, 7 | 8) {
                    variance.sqrt()
                } else {
                    variance
                })
            }
            _ => Value::number(if self.count == 0 { 0.0 } else { self.aggregate }),
        }
    }
}
