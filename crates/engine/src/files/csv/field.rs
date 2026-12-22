//! What a field of a file becomes in a cell.

use crate::eval::text_entry::{read_entry, Conventions, Entry, EntryFormat};
use crate::types::FormulaError;

/// How fields without a column type convert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Convert {
    /// What can't be anything else converts. A field that may be an
    /// identifier or that Excel is known to damage stays text.
    Safe,
    /// As when Excel opens the file, formulas included.
    Excel,
    /// Every field stays text.
    Nothing,
}

/// The type a caller gives a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnType {
    Text,
    Number,
    Date,
    Boolean,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FieldValue {
    Text,
    Entry(Entry),
    Boolean(bool),
    Error(FormulaError),
    /// Text that Excel enters as a formula. Whether it is a valid one shows
    /// when the sheet is complete.
    Formula,
}

/// The value of a field of a column without a type.
pub(crate) fn convert(text: &str, rule: Convert, conventions: &Conventions) -> FieldValue {
    match rule {
        Convert::Nothing => FieldValue::Text,
        Convert::Safe => safe(text, conventions),
        Convert::Excel => excel(text, conventions),
    }
}

/// The value of a field in a column of `column_type`, `None` when it doesn't
/// fit the type and stays text.
pub(crate) fn convert_typed(
    text: &str,
    column_type: ColumnType,
    conventions: &Conventions,
) -> Option<FieldValue> {
    match column_type {
        ColumnType::Text => Some(FieldValue::Text),
        ColumnType::Number => exact_number(text.trim_matches(' '), conventions)
            .map(FieldValue::Entry)
            .or_else(|| {
                read_entry(text, conventions)
                    .filter(|entry| !entry.format.is_date() && !entry.format.is_time())
                    .map(FieldValue::Entry)
            }),
        ColumnType::Date => typed_date(text, conventions).map(FieldValue::Entry),
        ColumnType::Boolean => typed_boolean(text).map(FieldValue::Boolean),
    }
}

/// A date or a time, also as `2024-01-02T03:04:05`, which Excel keeps as
/// text where nobody asked for a date.
fn typed_date(text: &str, conventions: &Conventions) -> Option<Entry> {
    let trimmed = text.trim_matches(' ');
    let entry = match trimmed.split_once('T') {
        Some((day, time)) if day.bytes().last().is_some_and(|last| last.is_ascii_digit()) => {
            read_entry(&format!("{day} {time}"), conventions)
        }
        _ => read_entry(trimmed, conventions),
    };
    entry.filter(|found| found.format.is_date() || found.format.is_time())
}

/// `TRUE` and `FALSE`, and what database exports write for them.
fn typed_boolean(text: &str) -> Option<bool> {
    let is = |word: &str| text.trim_matches(' ').eq_ignore_ascii_case(word);
    if is("true") || is("t") || is("1") {
        Some(true)
    } else if is("false") || is("f") || is("0") {
        Some(false)
    } else {
        None
    }
}

fn boolean(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("true") {
        Some(true)
    } else if text.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// The error values that a file can bring into a cell.
const ERRORS: [FormulaError; 9] = [
    FormulaError::DivZero,
    FormulaError::Ref,
    FormulaError::Num,
    FormulaError::Value,
    FormulaError::Name,
    FormulaError::Na,
    FormulaError::Spill,
    FormulaError::Calc,
    FormulaError::Null,
];

/// A boolean or an error value, which both rules read alike.
fn word(text: &str) -> Option<FieldValue> {
    match text.as_bytes().first()? {
        b't' | b'T' | b'f' | b'F' => boolean(text).map(FieldValue::Boolean),
        b'#' => ERRORS
            .into_iter()
            .find(|error| text.eq_ignore_ascii_case(error.sentinel()))
            .map(FieldValue::Error),
        _ => None,
    }
}

fn excel(text: &str, conventions: &Conventions) -> FieldValue {
    if let Some(value) = word(text) {
        return value;
    }
    if let Some(entry) = has_digit(text)
        .then(|| read_entry(text, conventions))
        .flatten()
    {
        return FieldValue::Entry(entry);
    }
    if text.len() > 1 && text.starts_with(['=', '+', '-', '@']) {
        return FieldValue::Formula;
    }
    FieldValue::Text
}

/// Digits of another script count: Excel reads those of 17 scripts.
fn has_digit(text: &str) -> bool {
    text.bytes()
        .any(|byte| byte.is_ascii_digit() || !byte.is_ascii())
}

fn safe(text: &str, conventions: &Conventions) -> FieldValue {
    if let Some(value) = word(text) {
        return value;
    }
    let trimmed = text.trim_matches(' ');
    if !trimmed.bytes().any(|byte| byte.is_ascii_digit()) {
        return FieldValue::Text;
    }
    match shape(trimmed, conventions) {
        Shape::Number => {
            exact_number(trimmed, conventions).map_or(FieldValue::Text, FieldValue::Entry)
        }
        Shape::Identifier => FieldValue::Text,
        Shape::Other => read_entry(text, conventions)
            .filter(|entry| is_unmistakable(trimmed, entry.format))
            .map_or(FieldValue::Text, FieldValue::Entry),
    }
}

/// Whether [`Convert::Safe`] keeps `text` as an identifier: digits that a
/// number would lose. One in a column makes the whole column text, so that
/// `00123` and `10123` stay the same kind of value.
pub(crate) fn is_identifier(text: &str, conventions: &Conventions) -> bool {
    shape(text.trim_matches(' '), conventions) == Shape::Identifier
}

/// The most digits of a whole number that every number type keeps exactly.
const EXACT_DIGITS: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// A plain decimal with an optional `-`, exponent and `%`.
    Number,
    /// Digits with leading zeros, more than a number keeps, a `+` before
    /// them, or a whole number and `E` as in the part number `2E3`.
    Identifier,
    Other,
}

fn shape(text: &str, conventions: &Conventions) -> Shape {
    let bytes = text.as_bytes();
    let digits_at = |start: usize| {
        bytes
            .iter()
            .skip(start)
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let start = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    let whole = digits_at(start);
    let is_padded = whole > 1 && bytes.get(start) == Some(&b'0');
    let mut at = start + whole;
    if at == bytes.len() {
        let is_identifier = is_padded || whole > EXACT_DIGITS || bytes.first() == Some(&b'+');
        return match (whole, is_identifier) {
            (0, _) => Shape::Other,
            (_, true) => Shape::Identifier,
            (_, false) => Shape::Number,
        };
    }

    let has_decimals = text
        .get(at..)
        .is_some_and(|rest| rest.starts_with(conventions.decimal));
    if has_decimals {
        at += conventions.decimal.len_utf8();
        let decimals = digits_at(at);
        at += decimals;
        if decimals == 0 {
            return Shape::Other;
        }
    }
    if whole == 0 && !has_decimals {
        return Shape::Other;
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let is_signed = matches!(bytes.get(at + 1), Some(b'-' | b'+'));
        let exponent_start = at + 1 + usize::from(is_signed);
        let exponent = digits_at(exponent_start);
        if exponent == 0 {
            return Shape::Other;
        }
        at = exponent_start + exponent;
        if at == bytes.len() && !has_decimals && !is_signed {
            return Shape::Identifier;
        }
    }
    let ends = at == bytes.len() || bytes.get(at..) == Some(b"%");
    // `0012.5` would lose digits too, but no identifier looks like it: it
    // stays text on its own, and its column does not.
    let keeps_digits = bytes.first() != Some(&b'+') && !is_padded && whole <= EXACT_DIGITS;
    if ends && keeps_digits {
        Shape::Number
    } else {
        Shape::Other
    }
}

/// A plain decimal as the nearest number, all its digits read. Excel keeps
/// 15 digits; a file that Sheetwrite or a database wrote has up to 17.
fn exact_number(text: &str, conventions: &Conventions) -> Option<Entry> {
    if !text.bytes().all(|byte| {
        byte.is_ascii_digit() || matches!(byte, b'.' | b',' | b'-' | b'+' | b'e' | b'E' | b'%')
    }) {
        return None;
    }
    let decimal = conventions.us_number(text)?;
    if decimal.contains(',') {
        return None;
    }
    let has_exponent = decimal.contains(['e', 'E']);
    let (number, format) = if let Some(percent) = decimal.strip_suffix('%') {
        if has_exponent {
            return None;
        }
        let format = if percent.contains('.') {
            EntryFormat::PercentDecimals
        } else {
            EntryFormat::Percent
        };
        // The exponent divides without a second rounding.
        (format!("{percent}e-2").parse::<f64>().ok()?, format)
    } else {
        let format = if has_exponent {
            EntryFormat::Scientific
        } else {
            EntryFormat::General
        };
        (decimal.parse::<f64>().ok()?, format)
    };
    // `-0` is 0 in a cell.
    number.is_finite().then_some(Entry {
        number: number + 0.0,
        format,
    })
}

/// Whether text that reads as `format` can be nothing else. `1/2`, `MARCH1`
/// and `Jan-26` have no year, `4:3` is a ratio, `(5)` a list number.
fn is_unmistakable(text: &str, format: EntryFormat) -> bool {
    match format {
        EntryFormat::General
        | EntryFormat::Scientific
        | EntryFormat::Fraction
        | EntryFormat::FractionTwoDigits
        | EntryFormat::DayMonth
        | EntryFormat::MonthYear => false,
        EntryFormat::Grouped
        | EntryFormat::GroupedDecimals
        | EntryFormat::Percent
        | EntryFormat::PercentDecimals
        | EntryFormat::Dollar
        | EntryFormat::DollarDecimals
        | EntryFormat::EuroBefore
        | EntryFormat::EuroBeforeDecimals
        | EntryFormat::EuroAfter
        | EntryFormat::EuroAfterDecimals => !text.starts_with('+'),
        EntryFormat::ShortDate | EntryFormat::ShortDateTime | EntryFormat::DayMonthYear => {
            longest_digit_run(text) == YEAR_DIGITS
        }
        EntryFormat::Time | EntryFormat::LongTime => minutes_have_two_digits(text),
        EntryFormat::TimeSeconds
        | EntryFormat::TimeFraction
        | EntryFormat::ClockTime
        | EntryFormat::ClockTimeSeconds => true,
    }
}

const YEAR_DIGITS: usize = 4;

fn longest_digit_run(text: &str) -> usize {
    text.split(|character: char| !character.is_ascii_digit())
        .map(str::len)
        .max()
        .unwrap_or(0)
}

fn minutes_have_two_digits(text: &str) -> bool {
    text.split(':')
        .nth(1)
        .is_some_and(|minutes| minutes.bytes().take_while(u8::is_ascii_digit).count() == 2)
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
