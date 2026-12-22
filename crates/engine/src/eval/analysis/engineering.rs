//! Engineering functions for number bases, bits, steps and the error
//! function: `BIN2DEC`, `BITAND`, `DELTA`, `ERF` and their relatives.

use std::borrow::Cow;

use super::super::functions::{require_arity, FuncAccumulator};
use super::super::lift::ValueArgs;
use super::super::value::text_from_value;
use super::arguments::number_arg;
use super::distributions::gamma_probability;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

family_functions! {
    #[expect(
        non_camel_case_types,
        clippy::upper_case_acronyms,
        reason = "variants spell the Excel names, with `_` for `.`"
    )]
    BIN2DEC,
    BIN2HEX,
    BIN2OCT,
    BITAND,
    BITLSHIFT,
    BITOR,
    BITRSHIFT,
    BITXOR,
    DEC2BIN,
    DEC2HEX,
    DEC2OCT,
    DELTA,
    ERF,
    ERF_PRECISE = "ERF.PRECISE",
    ERFC,
    ERFC_PRECISE = "ERFC.PRECISE",
    GESTEP,
    HEX2BIN,
    HEX2DEC,
    HEX2OCT,
    OCT2BIN,
    OCT2DEC,
    OCT2HEX,
}

/// The arguments of `function` that take one value: every argument. Every
/// function but the BIT ones came from the Analysis ToolPak, so a range
/// there is refused.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::BITAND
        | Function::BITLSHIFT
        | Function::BITOR
        | Function::BITRSHIFT
        | Function::BITXOR => ValueArgs::ALL,
        Function::BIN2DEC
        | Function::BIN2HEX
        | Function::BIN2OCT
        | Function::DEC2BIN
        | Function::DEC2HEX
        | Function::DEC2OCT
        | Function::DELTA
        | Function::ERF
        | Function::ERF_PRECISE
        | Function::ERFC
        | Function::ERFC_PRECISE
        | Function::GESTEP
        | Function::HEX2BIN
        | Function::HEX2DEC
        | Function::HEX2OCT
        | Function::OCT2BIN
        | Function::OCT2DEC
        | Function::OCT2HEX => ValueArgs::ALL.of_tool_pak(),
    }
}

/// Binary, octal and hexadecimal numbers have at most 10 digits.
const MAX_DIGITS: usize = 10;

/// 2^48, one above the largest argument of a bit function.
const BIT_LIMIT: f64 = 281_474_976_710_656.0;

/// The largest shift that `BITLSHIFT` and `BITRSHIFT` accept.
const MAX_SHIFT: f64 = 53.0;

const HALF: f64 = 0.5;

/// A number base with the bit width of its 10-digit two's complement form.
#[derive(Clone, Copy)]
struct Radix {
    base: u32,
    bits: u32,
}

const BINARY: Radix = Radix { base: 2, bits: 10 };
const OCTAL: Radix = Radix { base: 8, bits: 30 };
const DECIMAL: Radix = Radix { base: 10, bits: 0 };
const HEXADECIMAL: Radix = Radix { base: 16, bits: 40 };

impl Radix {
    /// 2^bits: the offset between a negative value and its two's complement.
    const fn modulus(self) -> i64 {
        1_i64 << self.bits
    }

    const fn minimum(self) -> i64 {
        -crate::convert::div_floor_nonnegative(self.modulus(), 2)
    }

    const fn maximum(self) -> i64 {
        crate::convert::div_floor_nonnegative(self.modulus(), 2) - 1
    }
}

pub(crate) fn evaluate(function: Function, values: &FuncAccumulator) -> EvalResult {
    let convert =
        |source, target| convert_between(source, target, values).unwrap_or_else(Value::Error);
    let result = match function {
        Function::BIN2DEC => return convert(BINARY, DECIMAL),
        Function::BIN2HEX => return convert(BINARY, HEXADECIMAL),
        Function::BIN2OCT => return convert(BINARY, OCTAL),
        Function::DEC2BIN => return convert(DECIMAL, BINARY),
        Function::DEC2HEX => return convert(DECIMAL, HEXADECIMAL),
        Function::DEC2OCT => return convert(DECIMAL, OCTAL),
        Function::HEX2BIN => return convert(HEXADECIMAL, BINARY),
        Function::HEX2DEC => return convert(HEXADECIMAL, DECIMAL),
        Function::HEX2OCT => return convert(HEXADECIMAL, OCTAL),
        Function::OCT2BIN => return convert(OCTAL, BINARY),
        Function::OCT2DEC => return convert(OCTAL, DECIMAL),
        Function::OCT2HEX => return convert(OCTAL, HEXADECIMAL),
        Function::BITAND | Function::BITOR | Function::BITXOR => bitwise(function, values),
        Function::BITLSHIFT | Function::BITRSHIFT => {
            bit_shift(function == Function::BITLSHIFT, values)
        }
        Function::DELTA => compare_step(values, |number, step| number == step),
        Function::GESTEP => compare_step(values, |number, step| number >= step),
        Function::ERF => error_function_between(values),
        Function::ERF_PRECISE => single_number(values).map(error_function),
        Function::ERFC | Function::ERFC_PRECISE => {
            single_number(values).map(complementary_error_function)
        }
    };

    result.map_or_else(Value::Error, Value::number)
}

fn convert_between(
    source: Radix,
    target: Radix,
    values: &FuncAccumulator,
) -> Result<Value, FormulaError> {
    let is_decimal_target = target.base == DECIMAL.base;
    require_arity(values, 1, if is_decimal_target { 1 } else { 2 })?;

    let number = if source.base == DECIMAL.base {
        decimal_argument(values)?
    } else {
        parse_digits(&digits_argument(values)?, source)?
    };

    if is_decimal_target {
        return Ok(Value::number(number as f64));
    }

    format_digits(number, target, places_argument(values)?).map(Value::text)
}

/// The digits of a binary, octal or hexadecimal argument. A number argument
/// is read as its decimal digits, so `BIN2DEC(101)` reads `101`.
fn digits_argument(values: &FuncAccumulator) -> Result<String, FormulaError> {
    match values.arg_value(0).unwrap_or(&Value::Blank) {
        Value::Bool(_) => Err(FormulaError::Value),
        Value::Number(number) if *number < 0.0 || number.fract() != 0.0 => Err(FormulaError::Num),
        value @ (Value::Number(_) | Value::Text(_) | Value::Blank | Value::Error(_)) => {
            text_from_value(value).map(Cow::into_owned)
        }
    }
}

/// The decimal argument of `DEC2BIN`, `DEC2OCT` and `DEC2HEX`, truncated.
fn decimal_argument(values: &FuncAccumulator) -> Result<i64, FormulaError> {
    let number = number_arg(values, 0, None)?.trunc();

    if number.abs() > HEXADECIMAL.modulus() as f64 {
        return Err(FormulaError::Num);
    }

    Ok(number as i64)
}

/// The optional `places` argument, truncated. Missing means no padding.
fn places_argument(values: &FuncAccumulator) -> Result<Option<usize>, FormulaError> {
    if values.arg_count() < 2 || values.arg_missing(1) {
        return Ok(None);
    }

    let places = number_arg(values, 1, None)?.trunc();

    if !(1.0..=MAX_DIGITS as f64).contains(&places) {
        return Err(FormulaError::Num);
    }

    Ok(Some(places as usize))
}

/// Reads up to 10 digits of `radix`. Ten digits with the highest bit set are
/// a negative number in two's complement. Empty text is zero.
fn parse_digits(text: &str, radix: Radix) -> Result<i64, FormulaError> {
    if text.len() > MAX_DIGITS {
        return Err(FormulaError::Num);
    }

    let mut number: i64 = 0;

    for character in text.chars() {
        let digit = character.to_digit(radix.base).ok_or(FormulaError::Num)?;
        number = number * i64::from(radix.base) + i64::from(digit);
    }

    if number > radix.maximum() {
        number -= radix.modulus();
    }

    Ok(number)
}

/// Writes `number` in `radix`. A negative number is written as its 10-digit
/// two's complement and ignores `places`.
fn format_digits(number: i64, radix: Radix, places: Option<usize>) -> Result<String, FormulaError> {
    if number < radix.minimum() || number > radix.maximum() {
        return Err(FormulaError::Num);
    }

    if number < 0 {
        return Ok(digits(number + radix.modulus(), radix.base));
    }

    let text = digits(number, radix.base);

    match places {
        Some(width) if text.len() > width => Err(FormulaError::Num),
        Some(width) => Ok(format!("{text:0>width$}")),
        None => Ok(text),
    }
}

/// The uppercase digits of a non-negative number.
fn digits(mut number: i64, base: u32) -> String {
    let mut reversed = Vec::with_capacity(MAX_DIGITS);

    loop {
        let digit = crate::convert::rem_floor_nonnegative(number, i64::from(base)) as u32;
        let character = char::from_digit(digit, base).unwrap_or('0');
        reversed.push(character.to_ascii_uppercase());
        number /= i64::from(base);

        if number == 0 {
            break;
        }
    }

    reversed.iter().rev().collect()
}

/// An argument of a bit function: an integer from 0 to 2^48 - 1. Any other
/// number is `#NUM!`.
fn bit_argument(values: &FuncAccumulator, index: usize) -> Result<u64, FormulaError> {
    let number = number_arg(values, index, None)?;

    if number < 0.0 || number >= BIT_LIMIT || number.fract() != 0.0 {
        return Err(FormulaError::Num);
    }

    Ok(number as u64)
}

/// `BITAND`, `BITOR` and `BITXOR`.
fn bitwise(function: Function, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 2, 2)?;
    let left = bit_argument(values, 0)?;
    let right = bit_argument(values, 1)?;

    let result = if function == Function::BITAND {
        left & right
    } else if function == Function::BITOR {
        left | right
    } else {
        left ^ right
    };

    Ok(result as f64)
}

/// `BITLSHIFT` and `BITRSHIFT`. A negative shift moves the other way.
fn bit_shift(is_left: bool, values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 2, 2)?;
    let number = bit_argument(values, 0)? as f64;
    let shift = number_arg(values, 1, None)?.trunc();

    if shift.abs() > MAX_SHIFT {
        return Err(FormulaError::Num);
    }

    let left_shift = if is_left { shift } else { -shift };
    let result = if left_shift >= 0.0 {
        number * 2f64.powf(left_shift)
    } else {
        (number / 2f64.powf(-left_shift)).floor()
    };

    if result >= BIT_LIMIT {
        return Err(FormulaError::Num);
    }

    Ok(result)
}

/// `DELTA(number1, [number2])` and `GESTEP(number, [step])`: 1 when the test
/// holds, else 0. The second number is 0 when it is omitted.
fn compare_step(values: &FuncAccumulator, test: impl Fn(f64, f64) -> bool) -> FormulaResult<f64> {
    require_arity(values, 1, 2)?;
    let number = number_arg(values, 0, None)?;
    let step = number_arg(values, 1, Some(0.0))?;

    Ok(if test(number, step) { 1.0 } else { 0.0 })
}

fn single_number(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 1, 1)?;

    number_arg(values, 0, None)
}

/// `ERF(lower_limit, [upper_limit])`: erf(lower) alone, or the integral
/// between the limits.
fn error_function_between(values: &FuncAccumulator) -> FormulaResult<f64> {
    require_arity(values, 1, 2)?;
    let lower = number_arg(values, 0, None)?;

    if values.arg_count() < 2 {
        return Ok(error_function(lower));
    }

    // Unlike the other optional arguments of the Analysis ToolPak, an empty
    // one is `#N/A` here: `=ERF(0.5,)` (verified in Excel 16.0.20625).
    if values.arg_missing(1) {
        return Err(FormulaError::Na);
    }

    let upper = number_arg(values, 1, None)?;

    Ok(error_function(upper) - error_function(lower))
}

/// erf(x) = sign(x) P(1/2, x^2), with the regularized lower incomplete gamma
/// function P.
fn error_function(argument: f64) -> f64 {
    let magnitude = gamma_probability(HALF, argument * argument, false).unwrap_or(1.0);

    magnitude.copysign(argument)
}

/// erfc(x) = Q(1/2, x^2) for x >= 0 and 2 - Q(1/2, x^2) below. Q is
/// calculated directly, so small right tails keep their precision.
fn complementary_error_function(argument: f64) -> f64 {
    let tail = gamma_probability(HALF, argument * argument, true).unwrap_or_default();

    if argument < 0.0 {
        2.0 - tail
    } else {
        tail
    }
}
