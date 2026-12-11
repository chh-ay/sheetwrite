//! Roman numerals (`ROMAN`, `ARABIC`) and numbers in a radix from 2 to 36
//! (`BASE`, `DECIMAL`).

use crate::calc::Func;
use crate::convert::excel_integer;
use crate::types::{EvalResult, FormulaError, Value};

use super::super::functions::{number_arg, require_arity, text_arg, FuncAccumulator};

const ROMAN_MAX: f64 = 3_999.0;
/// ROMAN form 4 is the simplified style, which `FALSE` also selects.
const SIMPLIFIED_FORM: f64 = 4.0;
/// The roman digits from the largest down, with their values. Even indexes
/// are powers of ten.
const ROMAN_DIGITS: [(u8, u16); 7] = [
    (b'M', 1000),
    (b'D', 500),
    (b'C', 100),
    (b'L', 50),
    (b'X', 10),
    (b'V', 5),
    (b'I', 1),
];
/// ARABIC and DECIMAL read at most 255 characters.
const MAX_TEXT_LENGTH: usize = 255;
const MIN_RADIX: f64 = 2.0;
const MAX_RADIX: f64 = 36.0;
/// BASE converts integers below 2^53, the exact integers of a double.
const BASE_LIMIT: f64 = 9_007_199_254_740_992.0;
const MAX_MIN_LENGTH: f64 = 255.0;

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the last function of the group takes the fallback arm; listing the 200 other Func variants adds nothing"
)]
pub(in crate::eval) fn apply(func: Func, values: &FuncAccumulator) -> EvalResult {
    let result = match func {
        Func::Roman => roman(values).map(Value::text),
        Func::Base => base(values).map(Value::text),
        Func::Arabic => arabic(values).map(Value::number),
        _ => decimal(values).map(Value::number),
    };

    result.unwrap_or_else(Value::Error)
}

/// ROMAN(number, [form]). Form 0 (or `TRUE`) is the classic style and form
/// 4 (or `FALSE`) the simplified one; forms 1 to 3 allow longer subtractive
/// pairs. A number below 0 or above 3999, or another form, is `#VALUE!`.
fn roman(values: &FuncAccumulator) -> Result<String, FormulaError> {
    require_arity(values, 1, 2)?;

    let number = number_arg(values, 0, None)?.trunc();
    let form = match values.arg_value(1) {
        Some(Value::Bool(true)) if !values.arg_missing(1) => 0.0,
        Some(Value::Bool(false)) if !values.arg_missing(1) => SIMPLIFIED_FORM,
        _ => number_arg(values, 1, Some(0.0))?.trunc(),
    };

    if !(0.0..=ROMAN_MAX).contains(&number) || !(0.0..=SIMPLIFIED_FORM).contains(&form) {
        return Err(FormulaError::Value);
    }

    // The checks above keep both whole numbers inside the target types.
    let whole_number = u16::try_from(excel_integer(number)?)
        .ok()
        .ok_or(FormulaError::Value)?;
    let form_index = usize::try_from(excel_integer(form)?)
        .ok()
        .ok_or(FormulaError::Value)?;
    Ok(roman_text(whole_number, form_index))
}

/// Writes each power of ten from the thousands down. A digit of 4 or 9 is a
/// subtractive pair; a larger form moves the smaller symbol of the pair to
/// smaller values while the pair still fits the number, so 499 is `CDXCIX`
/// in form 0 and `ID` in form 4.
fn roman_text(mut number: u16, form: usize) -> String {
    let mut text = String::new();

    for power in (0..ROMAN_DIGITS.len()).step_by(2) {
        let digit = number.div_euclid(ROMAN_DIGITS[power].1);

        if digit % 5 == 4 {
            let larger = if digit == 4 { power - 1 } else { power - 2 };
            let mut smaller = power;
            let mut steps = 0;

            while steps < form && smaller < ROMAN_DIGITS.len() - 1 {
                steps += 1;

                if ROMAN_DIGITS[larger].1 - ROMAN_DIGITS[smaller + 1].1 <= number {
                    smaller += 1;
                } else {
                    steps = form;
                }
            }

            text.push(char::from(ROMAN_DIGITS[smaller].0));
            text.push(char::from(ROMAN_DIGITS[larger].0));
            number = number + ROMAN_DIGITS[smaller].1 - ROMAN_DIGITS[larger].1;
        } else {
            if digit > 4 {
                text.push(char::from(ROMAN_DIGITS[power - 1].0));
            }

            for _ in 0..digit % 5 {
                text.push(char::from(ROMAN_DIGITS[power].0));
            }

            number %= ROMAN_DIGITS[power].1;
        }
    }

    text
}

/// ARABIC(text). Case and surrounding spaces are ignored, a leading `-`
/// makes the result negative, and an empty text is 0. A symbol before a
/// larger one is subtracted, so every ROMAN form reads back. A number, a
/// logical value or a character that is not a roman digit is `#VALUE!`.
fn arabic(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;

    if matches!(values.arg_value(0), Some(Value::Number(_) | Value::Bool(_))) {
        return Err(FormulaError::Value);
    }

    let raw = text_arg(values, 0, None)?;
    let text = raw.trim_matches(' ');

    if text.len() > MAX_TEXT_LENGTH {
        return Err(FormulaError::Value);
    }

    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text),
    };
    let mut total = 0.0;
    let mut previous = 0.0;

    for byte in digits.bytes().rev() {
        let value = roman_value(byte).ok_or(FormulaError::Value)?;

        if value < previous {
            total -= value;
        } else {
            total += value;
            previous = value;
        }
    }

    Ok(sign * total + 0.0)
}

fn roman_value(byte: u8) -> Option<f64> {
    let upper = byte.to_ascii_uppercase();

    ROMAN_DIGITS
        .iter()
        .find(|(symbol, _)| *symbol == upper)
        .map(|(_, value)| f64::from(*value))
}

fn radix_arg(values: &FuncAccumulator, index: usize) -> Result<u32, FormulaError> {
    let radix = number_arg(values, index, None)?.trunc();

    if !(MIN_RADIX..=MAX_RADIX).contains(&radix) {
        return Err(FormulaError::Num);
    }

    u32::try_from(excel_integer(radix)?)
        .ok()
        .ok_or(FormulaError::Num)
}

/// BASE(number, radix, [`min_length`]): the digits of an integer from 0 to
/// 2^53 - 1, in upper case, padded with zeros to `min_length` (0 to 255).
fn base(values: &FuncAccumulator) -> Result<String, FormulaError> {
    require_arity(values, 2, 3)?;

    let number = number_arg(values, 0, None)?.trunc();
    let radix = radix_arg(values, 1)?;
    let min_length = number_arg(values, 2, Some(0.0))?.trunc();

    if !(0.0..BASE_LIMIT).contains(&number) || !(0.0..=MAX_MIN_LENGTH).contains(&min_length) {
        return Err(FormulaError::Num);
    }

    let mut rest = u64::try_from(excel_integer(number)?)
        .ok()
        .ok_or(FormulaError::Num)?;
    let mut digits = Vec::new();

    loop {
        // The remainder is below the radix, at most 36.
        let digit = u32::try_from(rest % u64::from(radix))
            .ok()
            .and_then(|digit| char::from_digit(digit, radix))
            .unwrap_or('0');

        digits.push(digit.to_ascii_uppercase());
        rest /= u64::from(radix);

        if rest == 0 {
            break;
        }
    }

    let digit_count = usize::try_from(excel_integer(min_length)?)
        .ok()
        .ok_or(FormulaError::Num)?;
    let padding = digit_count.saturating_sub(digits.len());
    let mut text = "0".repeat(padding);

    text.extend(digits.iter().rev());

    Ok(text)
}

/// DECIMAL(text, radix): reads digits 0-9 and letters A-Z in any case. A
/// character that is not a digit of the radix is `#NUM!`.
fn decimal(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 2)?;

    let text = text_arg(values, 0, None)?;
    let radix = radix_arg(values, 1)?;

    if text.len() > MAX_TEXT_LENGTH {
        return Err(FormulaError::Num);
    }

    text.chars().try_fold(0.0, |total, character| {
        let digit = character.to_digit(radix).ok_or(FormulaError::Num)?;

        Ok(total * f64::from(radix) + f64::from(digit))
    })
}
