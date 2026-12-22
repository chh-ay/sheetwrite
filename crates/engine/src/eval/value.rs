//! Cached formula values, coercion, comparison, aggregation, and text formatting.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::hash::Hasher;

use rustc_hash::FxHasher;
use sheetwrite_base::compare_texts;

use crate::cells::{encode_num, encode_str_id, payload_num, payload_str_id};
use crate::sheet::SheetData;
use crate::types::{
    string_from_pool_ref, FormulaError, StringStorage, Value, KIND_BOOL, KIND_EMPTY, KIND_ERROR,
    KIND_NUMBER, KIND_STRING,
};

use super::info::error_number;
use super::number_format::{
    coerced_text, format_number, format_text, general_text, is_malformed, significant,
    significant_bounds,
};
pub(super) use text_value::read_date_time;
pub(super) use text_value::read_number;

pub(crate) mod text_entry;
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
        KIND_ERROR => Value::Error(FormulaError::from_calculated_or_value_error(payload)),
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

/// The numbers equal to one number at the 15 digits that operators and
/// criteria compare. Bounds let a scan compare without rounding each cell.
#[derive(Clone, Copy, Debug)]
pub(super) struct NumberBand {
    pub(super) low: f64,
    pub(super) high: f64,
}

impl NumberBand {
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

/// Whether two texts differ at most in case, which is all that an exact MATCH,
/// VLOOKUP and HLOOKUP and a pivot's groups forgive: `=` also calls "straße"
/// and "strasse" equal, and these don't.
pub(crate) fn differ_only_in_case(left: &str, right: &str) -> bool {
    for (left_byte, right_byte) in left.bytes().zip(right.bytes()) {
        if !left_byte.is_ascii() || !right_byte.is_ascii() {
            return small_letters(left).eq(small_letters(right));
        }
        if !left_byte.eq_ignore_ascii_case(&right_byte) {
            return false;
        }
    }
    left.len() == right.len()
}

/// A hash that is the same for all texts that [`differ_only_in_case`].
pub(crate) fn case_hash(text: &str) -> u64 {
    let mut hasher = FxHasher::default();
    for letter in small_letters(text) {
        hasher.write_u32(u32::from(letter));
    }
    hasher.finish()
}

/// A sigma is one letter wherever it stands in the word.
fn small_letters(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|letter| if letter == 'ς' { 'σ' } else { letter })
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
        (Value::Text(left), Value::Text(right)) => Ok(compare_texts(left, right)),
        (Value::Bool(left), Value::Bool(right)) => Ok(left.cmp(right)),
        _ => Ok(value_rank(left_value).cmp(&value_rank(right_value))),
    }
}

/// Errors follow the other values; an empty cell is last in both directions.
pub(super) fn compare_sorted(left: &Value, right: &Value, is_descending: bool) -> Ordering {
    let ascending = match (left, right) {
        (Value::Blank, Value::Blank) => return Ordering::Equal,
        (Value::Blank, _) => return Ordering::Greater,
        (_, Value::Blank) => return Ordering::Less,
        (Value::Text(left_text), Value::Text(right_text)) => compare_texts(left_text, right_text),
        (Value::Error(left_error), Value::Error(right_error)) => {
            error_number(*left_error).cmp(&error_number(*right_error))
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

/// Compares numbers at 15 digits; lookups, sorts and UNIQUE compare every bit.
#[inline]
pub(super) fn compare_operands(
    left_value: &Value,
    right_value: &Value,
) -> Result<Ordering, FormulaError> {
    let (Value::Number(left), Value::Number(right)) = (left_value, right_value) else {
        return compare_values(left_value, right_value);
    };

    let distance = (left - right).abs();
    // One unit of the 15th digit is at most 1E-14 of the number.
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
        // An empty cell is skipped, and an empty argument is 0, as in Excel.
        Value::Blank => Ok((!from_range).then_some(0.0)),
        Value::Error(error) => Err(*error),
    }
}

/// Text in a cell counts when it reads as a number, unlike in SUM. Empty cells
/// and empty arguments are skipped.
pub(super) fn whole_number_operand(value: &Value) -> Result<Option<f64>, FormulaError> {
    match value {
        Value::Bool(_) => Err(FormulaError::Value),
        Value::Blank => Ok(None),
        Value::Number(_) | Value::Text(_) | Value::Error(_) => aggregate_number(value, false),
    }
}

pub(super) fn format_basic_text(value: &Value, format: &str) -> Result<String, FormulaError> {
    if is_malformed(format) {
        return Err(if let Value::Error(error) = value {
            *error
        } else {
            FormulaError::Value
        });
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
