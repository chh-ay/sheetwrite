//! Cached formula values, coercion, comparison, aggregation, and text formatting.

use std::borrow::Cow;
use std::cmp::Ordering;

use crate::cells::{encode_num, encode_str_id, payload_num, payload_str_id};
use crate::sheet::SheetData;
use crate::types::{
    string_from_pool_ref, FormulaError, StringStorage, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR,
    KIND_NUMBER, KIND_STRING,
};

use super::number_format::{
    coerced_text, format_number, format_text, general_text, is_malformed, significant,
    significant_bounds,
};
pub(super) use text_value::read_date_time;
pub(super) use text_value::read_number;

mod text_value;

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

/// The numbers that are equal to one number: Excel's comparison operators
/// and criteria compare 15 significant digits, so `0.1+0.2` is equal to 0.3
/// (Excel 16.0). Two bounds found once let a scan compare each cell without
/// rounding it.
#[derive(Clone, Copy, Debug)]
pub(super) struct NumberBand {
    pub(super) low: f64,
    pub(super) high: f64,
}

impl NumberBand {
    /// The finite `number` and every double with its 15 significant digits.
    pub(super) fn around(number: f64) -> Self {
        let (near, far) = significant_bounds(number.abs());
        if number < 0.0 {
            Self {
                low: -far,
                high: -near,
            }
        } else {
            Self {
                low: near,
                high: far,
            }
        }
    }

    pub(super) fn compare(self, number: f64) -> Ordering {
        if number < self.low {
            Ordering::Less
        } else if number > self.high {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    }
}

/// Excel's rule for reading text as a number ([`read_number`]): a number
/// with its sign, currency, parentheses or `%`, a fraction, a date, a time,
/// or a date and a time. Arithmetic, number arguments, VALUE, and the number
/// fallback of date arguments all read text with this one rule; NUMBERVALUE
/// takes its own separators, and formula number literals belong to the
/// parser.
///
/// Kept out of line: arithmetic on numbers is the hot path of
/// `number_from_value`, and inlining the text reader into every operator
/// would grow it for text that is rare there.
#[inline(never)]
pub(crate) fn number_from_text(text: &str) -> Result<f64, FormulaError> {
    read_number(text).ok_or(FormulaError::Value)
}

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

/// The order SORT, SORTBY and the groupings give two values: numbers, text,
/// logical values, then errors by their Excel number. An empty cell is last
/// whichever way the values are sorted, so `is_descending` turns only the
/// rest around (Excel 16.0).
pub(super) fn compare_sorted(left: &Value, right: &Value, is_descending: bool) -> Ordering {
    let ascending = match (left, right) {
        (Value::Blank, Value::Blank) => return Ordering::Equal,
        (Value::Blank, _) => return Ordering::Greater,
        (_, Value::Blank) => return Ordering::Less,
        (Value::Error(left_error), Value::Error(right_error)) => {
            left_error.excel_number().cmp(&right_error.excel_number())
        }
        _ => {
            compare_values(left, right).unwrap_or_else(|_| value_rank(left).cmp(&value_rank(right)))
        }
    };
    if is_descending {
        ascending.reverse()
    } else {
        ascending
    }
}

/// The order the comparison operators and SWITCH give two values: the order
/// of [`compare_values`], with numbers compared at 15 significant digits.
/// Lookups, sorts and UNIQUE compare every bit (Excel 16.0).
#[inline]
pub(super) fn compare_operands(
    left_value: &Value,
    right_value: &Value,
) -> Result<Ordering, FormulaError> {
    let (Value::Number(left), Value::Number(right)) = (left_value, right_value) else {
        return compare_values(left_value, right_value);
    };
    let distance = (left - right).abs();
    // Numbers further apart than one unit of the 15th digit, which is at most
    // 1E-14 of the number, never share their digits.
    let ordering = if distance == 0.0 || distance > right.abs() * 1.1e-14 {
        left.partial_cmp(right)
    } else {
        compare_significant(*left, *right)
    };
    ordering.ok_or(FormulaError::Num)
}

#[cold]
#[inline(never)]
fn compare_significant(left: f64, right: f64) -> Option<Ordering> {
    significant(left).partial_cmp(&significant(right))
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

/// The number GCD, LCM and MULTINOMIAL read in `value`, typed or in a cell:
/// text counts when it reads as a number, a logical value is `#VALUE!`, and an
/// empty cell or argument is skipped (Excel 16.0).
pub(super) fn whole_number_operand(value: &Value) -> Result<Option<f64>, FormulaError> {
    match value {
        Value::Bool(_) => Err(FormulaError::Value),
        _ => aggregate_number(value, false),
    }
}

/// TEXT: a date or time format, or an Excel number format code. Text that
/// reads as a number is formatted as that number, as in Excel; any other text
/// and a logical value take the code's text section. An empty cell is the
/// number 0. A code this formatter cannot read gives the General text of the
/// number.
pub(super) fn format_basic_text(value: &Value, format: &str) -> Result<String, FormulaError> {
    if is_malformed(format) {
        return match value {
            Value::Error(error) => Err(*error),
            _ => Err(FormulaError::Value),
        };
    }
    let number = match value {
        Value::Number(number) if number.is_finite() => *number,
        Value::Number(_) => return Err(FormulaError::Num),
        Value::Blank => 0.0,
        Value::Text(text) => match read_number(text) {
            Some(number) => number,
            None => return Ok(format_text(text, format)),
        },
        Value::Bool(flag) => return Ok(format_text(boolean_text(*flag), format)),
        Value::Error(error) => return Err(*error),
    };
    Ok(format_number(number, format)?.unwrap_or_else(|| general_text(number)))
}
