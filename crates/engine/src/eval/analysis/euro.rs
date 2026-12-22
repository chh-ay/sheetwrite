//! EUROCONVERT, the function of Excel's Euro Currency Tools add-in: the fixed
//! conversion rates of the currencies that became the euro, and the add-in's
//! rounding. The add-in is a VBA macro, so its arguments convert as VBA
//! converts a cell value (TRUE is -1, `"&H10"` is 16, `"5-"` is -5) and any
//! argument it cannot read, an error included, is `#VALUE!`.

use crate::calc::Ast;
use crate::convert::excel_integer;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value};

use super::super::array::ast_produces_array;
use super::super::matrix::{optional_ast, range_from_ast};
use super::super::number_format::{round_decimal, significant, Rounding};
use super::super::{EvalAt, EvalPass, ValueArgs};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    EUROCONVERT,
}

/// No argument takes one value for the engine to lift: the add-in reads each
/// one itself.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::EUROCONVERT => ValueArgs::NONE,
    }
}

/// One currency: its ISO code, units per euro and the decimals a converted
/// amount is rounded to, as the add-in's table lists them. Latvia, Lithuania,
/// Croatia and later members are not in it.
struct Currency {
    code: &'static str,
    rate: f64,
    decimals: i32,
}

const fn currency(code: &'static str, rate: f64, decimals: i32) -> Currency {
    Currency {
        code,
        rate,
        decimals,
    }
}

const CURRENCIES: [Currency; 18] = [
    currency("ATS", 13.7603, 2),
    currency("BEF", 40.3399, 0),
    currency("CYP", 0.585_274, 2),
    currency("DEM", 1.95583, 2),
    currency("EEK", 15.6466, 2),
    currency("ESP", 166.386, 0),
    currency("EUR", 1.0, 2),
    currency("FIM", 5.94573, 2),
    currency("FRF", 6.55957, 2),
    currency("GRD", 340.75, 0),
    currency("IEP", 0.787_564, 2),
    currency("ITL", 1936.27, 0),
    currency("LUF", 40.3399, 0),
    currency("MTL", 0.4293, 2),
    currency("NLG", 2.20371, 2),
    currency("PTE", 200.482, 0),
    currency("SIT", 239.64, 2),
    currency("SKK", 30.126, 2),
];

const MIN_ARGUMENTS: usize = 3;
const MAX_ARGUMENTS: usize = 5;
/// The fewest decimals the add-in accepts for the intermediate euro amount.
const MIN_TRIANGULATION_DECIMALS: i64 = 3;
/// VBA's Integer, which the add-in converts the triangulation precision to:
/// a larger value overflows, and the add-in reports `#NUM!`.
const VBA_INTEGER_MAX: f64 = 32_767.5;
/// VBA's `True` is -1.
const VBA_TRUE: f64 = -1.0;

/// The value of one argument as a VBA macro receives a cell: a single-cell
/// range is its value, and a larger range or an array is refused.
fn argument(
    store: &CellStore,
    ast: &Ast,
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
    depth: usize,
) -> Result<Value, FormulaError> {
    let names = store.name_scope(sheet);
    if range_from_ast(ast, names).is_some() || ast_produces_array(ast, pass.shapes(names)) {
        let matrix = store.eval_matrix_arg(ast, sheet, pass, depth + 1)?;
        if matrix.values.len() != 1 {
            return Err(FormulaError::Value);
        }
        return Ok(matrix.into_first());
    }
    Ok(store.eval_ast(ast, sheet, pass, depth + 1))
}

/// VBA's `CDbl` of a value.
fn vba_number(value: &Value) -> Result<f64, FormulaError> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Bool(flag) => Ok(if *flag { VBA_TRUE } else { 0.0 }),
        Value::Blank => Ok(0.0),
        Value::Text(text) => vba_text_number(text).ok_or(FormulaError::Value),
        Value::Error(_) => Err(FormulaError::Value),
    }
}

/// VBA's `CBool` of a value: a number is true when it is not zero.
fn vba_bool(value: &Value) -> Result<bool, FormulaError> {
    if let Value::Text(text) = value {
        let trimmed = text.trim();
        if trimmed.eq_ignore_ascii_case("TRUE") {
            return Ok(true);
        }
        if trimmed.eq_ignore_ascii_case("FALSE") {
            return Ok(false);
        }
    }
    vba_number(value).map(|number| number != 0.0)
}

/// VBA's `CInt`: halves round to even, and a value outside Integer overflows.
fn vba_integer(value: &Value) -> Result<i64, FormulaError> {
    if matches!(value, Value::Bool(_) | Value::Blank) {
        return Err(FormulaError::Value);
    }
    let number = vba_number(value)?;
    if number.abs() >= VBA_INTEGER_MAX {
        return Err(FormulaError::Num);
    }
    excel_integer(number.round_ties_even())
}

/// VBA's reading of text as a number under the en-US locale: surrounding
/// spaces, a leading or trailing sign, parentheses for a negative, a `$`,
/// `,` group separators between any digits, and an `E` or `D` exponent.
/// `&H` and `&O` are hexadecimal and octal Integer or Long literals. Dates,
/// times, fractions and `%` are not numbers to it.
fn vba_text_number(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(' ');
    if let Some(literal) = trimmed.get(..2) {
        if literal.eq_ignore_ascii_case("&H") {
            return radix_literal(trimmed.get(2..)?, 16);
        }
        if literal.eq_ignore_ascii_case("&O") {
            return radix_literal(trimmed.get(2..)?, 8);
        }
    }
    let (negative, body) = match trimmed
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
    {
        Some(inner) => (true, inner.trim_matches(' ')),
        None => (false, trimmed),
    };
    let (sign, rest) = signed_body(body)?;
    let magnitude = plain_decimal(rest.strip_prefix('$').unwrap_or(rest))?;
    Some(if negative == (sign < 0.0) {
        magnitude
    } else {
        -magnitude
    })
}

/// The sign of `body`, written before or after it, and the rest.
fn signed_body(body: &str) -> Option<(f64, &str)> {
    let leading = body
        .strip_prefix('-')
        .map(|rest| (-1.0, rest))
        .or_else(|| body.strip_prefix('+').map(|rest| (1.0, rest)));
    if let Some((sign, rest)) = leading {
        return Some((sign, rest.trim_start_matches(' ')));
    }
    let trailing = body
        .strip_suffix('-')
        .map(|rest| (-1.0, rest))
        .or_else(|| body.strip_suffix('+').map(|rest| (1.0, rest)));
    Some(trailing.map_or((1.0, body), |(sign, rest)| {
        (sign, rest.trim_end_matches(' '))
    }))
}

/// Digits with `,` group separators, one `.` and an `E` or `D` exponent.
fn plain_decimal(body: &str) -> Option<f64> {
    let mut plain = String::with_capacity(body.len());
    let mut seen_digit = false;
    let mut seen_point = false;
    let mut chars = body.chars();
    while let Some(character) = chars.next() {
        match character {
            '0'..='9' => {
                seen_digit = true;
                plain.push(character);
            }
            ',' if seen_digit && !seen_point => {}
            '.' if !seen_point => {
                seen_point = true;
                plain.push('.');
            }
            'e' | 'E' | 'd' | 'D' if seen_digit => {
                plain.push('e');
                plain.extend(chars.by_ref());
                break;
            }
            _ => return None,
        }
    }
    if !seen_digit {
        return None;
    }
    plain
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

/// A VBA `&H` or `&O` literal: an Integer up to 16 bits, else a Long up to
/// 32, each read as two's complement.
fn radix_literal(digits: &str, radix: u32) -> Option<f64> {
    let value = u32::from_str_radix(digits, radix).ok()?;
    let integer = u16::try_from(value)
        .ok()
        .filter(|_| digits.trim_start_matches('0').len() <= 4);
    Some(integer.map_or_else(
        || f64::from(i32::from_ne_bytes(value.to_ne_bytes())),
        |short| f64::from(i16::from_ne_bytes(short.to_ne_bytes())),
    ))
}

fn find_currency(value: &Value) -> Result<&'static Currency, FormulaError> {
    let Value::Text(code) = value else {
        return Err(FormulaError::Value);
    };
    CURRENCIES
        .iter()
        .find(|currency| currency.code.eq_ignore_ascii_case(code))
        .ok_or(FormulaError::Value)
}

struct Conversion {
    number: f64,
    source: &'static Currency,
    target: &'static Currency,
    full_precision: bool,
    triangulation: Option<i32>,
}

fn conversion(
    store: &CellStore,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<Conversion, FormulaError> {
    let EvalAt { sheet, depth } = at;
    if !(MIN_ARGUMENTS..=MAX_ARGUMENTS).contains(&arguments.len()) {
        return Err(FormulaError::Value);
    }
    let mut value = |index: usize| {
        optional_ast(arguments, index).map(|ast| argument(store, ast, sheet, pass, depth))
    };
    // The add-in reads the amount and both precisions before it looks the
    // currencies up: EUROCONVERT(1,"XXX","EUR",TRUE,1E10) is #NUM!.
    let number = vba_number(&value(0).unwrap_or(Ok(Value::Blank))?)?;
    let full_precision = value(3).map_or(Ok(false), |read| vba_bool(&read?))?;
    let triangulation = match value(4) {
        None => None,
        Some(read) => {
            let decimals = vba_integer(&read?)?;
            if decimals < MIN_TRIANGULATION_DECIMALS {
                return Err(FormulaError::Value);
            }
            Some(i32::try_from(decimals)?)
        }
    };
    let source = find_currency(&value(1).unwrap_or(Ok(Value::Blank))?)?;
    let target = find_currency(&value(2).unwrap_or(Ok(Value::Blank))?)?;
    Ok(Conversion {
        number,
        source,
        target,
        full_precision,
        triangulation,
    })
}

/// The amount in the target currency. A currency converted to itself keeps
/// the amount unrounded. Otherwise the amount goes through the euro, rounded
/// to the triangulation decimals when they are given, and the result to the
/// target currency's decimals unless full precision is asked for.
fn convert(conversion: &Conversion) -> Result<f64, FormulaError> {
    let Conversion {
        number,
        source,
        target,
        full_precision,
        triangulation,
    } = *conversion;
    if source.code == target.code {
        return Ok(number);
    }
    // The add-in keeps the euro amount to 15 significant digits, and rounds
    // it to the triangulation decimals only when it converts to euros.
    let euro = if source.code == "EUR" {
        number
    } else {
        let euro_digits = significant(number / source.rate);
        triangulation.map_or(euro_digits, |decimals| {
            round_decimal(euro_digits, decimals, Rounding::Nearest)
        })
    };
    let amount = euro * target.rate;
    if full_precision {
        return if amount.is_finite() {
            Ok(amount)
        } else {
            Err(FormulaError::Num)
        };
    }
    // The add-in's rounding of an amount past the largest number gives 0.
    if !amount.is_finite() {
        return Ok(0.0);
    }
    Ok(round_decimal(amount, target.decimals, Rounding::Nearest))
}

pub(crate) fn evaluate_ast(
    store: &CellStore,
    _: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    conversion(store, arguments, at, pass)
        .and_then(|request| convert(&request))
        .map_or_else(Value::Error, Value::number)
}
