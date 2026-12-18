//! Cached formula values, coercion, comparison, aggregation, and text formatting.

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::cells::{encode_num, encode_str_id, payload_num, payload_str_id};
use crate::sheet::SheetData;
use crate::types::{
    string_from_pool_ref, FormulaError, StringStorage, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR,
    KIND_NUMBER, KIND_STRING,
};

use super::date::{parse_date, parse_time_with_date, DateAndTime};
use super::number_format::{coerced_text, format_number, general_text};
use super::text::{parse_number, InnerSpaces};

/// The calculated-slot encoding of a result value; text joins the pool.
pub(crate) fn calculated_slot(strings: &mut StringStorage, value: &Value) -> (u8, u64) {
    match value {
        Value::Number(number) => (KIND_NUMBER, encode_num(*number)),
        Value::Text(text) => (KIND_STRING, encode_str_id(strings.intern(text))),
        Value::Bool(flag) => (KIND_BOOL, encode_num(f64::from(*flag))),
        Value::Blank => (KIND_EMPTY, 0),
        // A circular reference shows 0, as in Excel.
        Value::Error(FormulaError::Circular) => (KIND_NUMBER, encode_num(0.0)),
        Value::Error(error) => (KIND_ERROR, error.slot() as u64),
    }
}

/// The one letter whose lowercase depends on its neighbors: `to_lowercase`
/// folds it to a final sigma at the end of a word.
const CAPITAL_SIGMA: char = 'Σ';

/// Appends the case fold of `text` to `folded`: `text.to_lowercase()`, the
/// fold lookups, pivot keys and Data Model keys all compare by, without a
/// new allocation. ASCII text, the common case, folds byte by byte.
pub(crate) fn fold_case_into(text: &str, folded: &mut String) {
    if text.is_ascii() {
        let start = folded.len();
        folded.push_str(text);
        folded[start..].make_ascii_lowercase();
    } else if text.contains(CAPITAL_SIGMA) {
        // Only the whole-string mapping knows a sigma's context; every other
        // letter folds the same one at a time.
        folded.push_str(&text.to_lowercase());
    } else {
        folded.extend(text.chars().flat_map(char::to_lowercase));
    }
}

pub(super) fn cached_formula_value(
    sheet: &SheetData,
    strings: &StringStorage,
    index: usize,
    error: Option<FormulaError>,
) -> Value {
    if let Some(stored) = error {
        return Value::Error(stored);
    }

    let Some((kind, payload)) = sheet.cells.calculated_cell_at(index) else {
        return Value::number(sheet.cells.num_at(index));
    };
    match kind {
        KIND_STRING => string_from_pool_ref(strings, payload_str_id(payload))
            .map(Value::text)
            .unwrap_or(Value::Error(FormulaError::Ref)),
        KIND_BOOL => Value::Bool(payload_num(payload) != 0.0),
        KIND_EMPTY => Value::Blank,
        KIND_NUMBER => Value::number(payload_num(payload)),
        KIND_ERROR => Value::Error(FormulaError::of_payload(payload)),
        _ => unreachable!("unsupported calculated scalar kind: {kind}"),
    }
}

/// The text Excel shows for a boolean.
pub(crate) const fn boolean_text(value: bool) -> &'static str {
    if value {
        "TRUE"
    } else {
        "FALSE"
    }
}

/// A finite decimal number written plainly (`1e3`, `.5`, `-2`), the first
/// stage of `number_from_text`. Criteria operands read only this stage, since
/// criteria compare text cells as text. Rust's float syntax also reads `inf`
/// and `NaN`, which are text to Excel, so non-finite results are rejected.
pub(super) fn plain_number(text: &str) -> Option<f64> {
    crate::convert::excel_decimal(text.trim()).filter(|value| value.is_finite())
}

/// Excel's rule for reading text as a number: a plain number, a date
/// (`2024-01-31`, `1/31/2024`), a time with or without a date (`13:30`,
/// `2024-01-31 13:30`), or a number with `,` group separators and trailing
/// `%` (`1,234.5%`). The date or number must be the whole text, apart from
/// surrounding spaces: `2024-01-31 notes` and `1 234` are text.
/// Arithmetic, number arguments, VALUE, and the number fallback of date
/// arguments all read text with this one rule; NUMBERVALUE takes its own
/// separators, and formula number literals belong to the parser.
///
/// Kept out of line: arithmetic on numbers is the hot path of
/// `number_from_value`, and inlining the date and separator parsers into every
/// operator would grow it for text that is rare there.
#[inline(never)]
pub(crate) fn number_from_text(text: &str) -> Result<f64, FormulaError> {
    if let Some(number) = plain_number(text) {
        return Ok(number);
    }

    let trimmed = text.trim();
    if let Some(serial) = parse_date(trimmed) {
        return Ok(serial);
    }
    if let Some(DateAndTime { date, time }) = parse_time_with_date(trimmed) {
        return Ok(date.map_or(time, |day| day.floor() + time));
    }
    if !whole_groups(trimmed) {
        return Err(FormulaError::Value);
    }
    parse_number(trimmed, '.', Some(','), InnerSpaces::Reject)
}

/// Whether each `,` before the decimal point follows a digit and comes before
/// at least three digits, as Excel needs to read it as a group separator:
/// `1,500` and `1,5000` are numbers, `1,5` and `12,34,567` are text.
fn whole_groups(text: &str) -> bool {
    let integer = text.split_once('.').map_or(text, |(whole, _)| whole);
    let mut groups = integer.split(',');
    let first_ends_in_digit = groups
        .next()
        .is_some_and(|first| first.ends_with(|character: char| character.is_ascii_digit()));
    let rest_are_whole =
        groups.all(|group| group.bytes().take_while(u8::is_ascii_digit).count() >= GROUP_DIGITS);
    !integer.contains(',') || (first_ends_in_digit && rest_are_whole)
}

/// The fewest digits after a group separator.
const GROUP_DIGITS: usize = 3;

/// Arithmetic's rule for one operand. Empty or blank text is text that is
/// not a number, so `=""+1` is `#VALUE!`, as in Excel; only an empty cell
/// counts as 0.
pub(super) fn number_from_value(value: &Value) -> Result<f64, FormulaError> {
    match value {
        Value::Number(number) if number.is_finite() => Ok(*number),
        Value::Number(_) => Err(FormulaError::Num),
        Value::Bool(flag) => Ok(if *flag { 1.0 } else { 0.0 }),
        Value::Text(text) => number_from_text(text),
        Value::Blank => Ok(0.0),
        Value::Error(error) => Err(*error),
    }
}

pub(super) fn bool_from_value(value: &Value) -> Result<bool, FormulaError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(number) if number.is_finite() => Ok(*number != 0.0),
        Value::Number(_) => Err(FormulaError::Num),
        Value::Text(text) => {
            let trimmed = text.trim();
            if trimmed.eq_ignore_ascii_case("TRUE") {
                Ok(true)
            } else if trimmed.eq_ignore_ascii_case("FALSE") {
                Ok(false)
            } else {
                Err(FormulaError::Value)
            }
        }
        Value::Blank => Ok(false),
        Value::Error(error) => Err(*error),
    }
}

pub(crate) fn text_from_value(value: &Value) -> Result<Cow<'_, str>, FormulaError> {
    match value {
        Value::Number(number) if number.is_finite() => Ok(Cow::Owned(coerced_text(*number))),
        Value::Number(_) => Err(FormulaError::Num),
        Value::Text(text) => Ok(Cow::Borrowed(text)),
        Value::Bool(flag) => Ok(Cow::Borrowed(boolean_text(*flag))),
        Value::Error(error) => Err(*error),
        Value::Blank => Ok(Cow::Borrowed("")),
    }
}

/// Case-insensitive text order. ASCII text folds byte by byte without
/// allocating, which is the common case for sheet text; anything else uses
/// the lowercase mapping, whose length can change.
pub(crate) fn compare_text_case_insensitive(left: &str, right: &str) -> Ordering {
    if left.is_ascii() && right.is_ascii() {
        return left
            .bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(right.bytes().map(|byte| byte.to_ascii_lowercase()));
    }

    left.to_lowercase().cmp(&right.to_lowercase())
}

pub(super) fn compare_values(
    left_value: &Value,
    right_value: &Value,
) -> Result<Ordering, FormulaError> {
    match (left_value, right_value) {
        (Value::Blank, Value::Blank) => Ok(Ordering::Equal),
        (Value::Blank, Value::Number(right)) => 0.0f64.partial_cmp(right).ok_or(FormulaError::Num),
        (Value::Number(left), Value::Blank) => left.partial_cmp(&0.0).ok_or(FormulaError::Num),
        (Value::Blank, Value::Text(right)) => Ok("".cmp(right.as_ref())),
        (Value::Text(left), Value::Blank) => Ok(left.as_ref().cmp("")),
        (Value::Blank, Value::Bool(right)) => Ok(false.cmp(right)),
        (Value::Bool(left), Value::Blank) => Ok(left.cmp(&false)),
        (Value::Error(error), _) | (_, Value::Error(error)) => Err(*error),
        (Value::Number(left), Value::Number(right)) => {
            left.partial_cmp(right).ok_or(FormulaError::Num)
        }
        (Value::Text(left), Value::Text(right)) => Ok(compare_text_case_insensitive(left, right)),
        (Value::Bool(left), Value::Bool(right)) => Ok(left.cmp(right)),
        _ => Ok(value_rank(left_value).cmp(&value_rank(right_value))),
    }
}

const fn value_rank(value: &Value) -> u8 {
    match value {
        Value::Blank => 0,
        Value::Number(_) => 1,
        Value::Text(_) => 2,
        Value::Bool(_) => 3,
        Value::Error(_) => 4,
    }
}

pub(super) fn aggregate_number(
    value: &Value,
    from_range: bool,
) -> Result<Option<f64>, FormulaError> {
    match value {
        Value::Number(number) if number.is_finite() => Ok(Some(*number)),
        Value::Number(_) => Err(FormulaError::Num),
        Value::Bool(flag) => {
            if from_range {
                Ok(None)
            } else {
                Ok(Some(if *flag { 1.0 } else { 0.0 }))
            }
        }
        Value::Text(text) => {
            if from_range {
                Ok(None)
            } else {
                number_from_text(text).map(Some)
            }
        }
        Value::Blank => Ok(None),
        Value::Error(error) => Err(*error),
    }
}

/// TEXT: a date or time format, or an Excel number format code. A code this
/// formatter cannot read gives the General text of the number.
pub(super) fn format_basic_text(value: &Value, format: &str) -> Result<String, FormulaError> {
    let Value::Number(number) = value else {
        return text_from_value(value).map(Cow::into_owned);
    };

    if !number.is_finite() {
        return Err(FormulaError::Num);
    }
    Ok(format_number(*number, format)?.unwrap_or_else(|| general_text(*number)))
}
