use crate::calculate::text_entry::may_start_entry;
use crate::calculate::text_entry::read_entry;
use crate::calculate::text_entry::read_iso_date;
use crate::calculate::text_entry::Conventions;
use crate::calculate::text_entry::Entry;
use crate::calculate::text_entry::EntryFormat;
use crate::value::types::FormulaError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Convert {
    /// Converts only what can be nothing else, so identifiers keep their digits.
    KeepIdentifiers,
    LikeExcel,
    TextOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnType {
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

    /// Not checked yet: it can name cells further down.
    Formula,
}

pub(crate) fn convert(text: &str, rule: Convert, conventions: &Conventions) -> FieldValue {
    match rule {
        Convert::TextOnly => FieldValue::Text,
        Convert::KeepIdentifiers => keep_identifiers(text, conventions),
        Convert::LikeExcel => like_excel(text, conventions),
    }
}

/// `None` when the field does not fit the type.
pub(crate) fn convert_typed(
    text: &str,
    column_type: ColumnType,
    conventions: &Conventions,
) -> Option<FieldValue> {
    match column_type {
        ColumnType::Text => Some(FieldValue::Text),
        ColumnType::Number => conventions
            .read_common(text)
            .or_else(|| exact_number(text.trim_matches(' '), conventions))
            .map(FieldValue::Entry)
            .or_else(|| {
                // First, because trying every form of typed text costs far more.
                if !groups_by_thousands(text, conventions) {
                    return None;
                }

                read_entry(text, conventions)
                    .filter(|entry| !entry.format.is_date() && !entry.format.is_time())
                    .map(FieldValue::Entry)
            }),
        ColumnType::Date => typed_date(text, conventions).map(FieldValue::Entry),
        ColumnType::Boolean => typed_boolean(text).map(FieldValue::Boolean),
    }
}

/// Also `2024-01-02T03:04:05`, which Excel keeps as text.
fn typed_date(text: &str, conventions: &Conventions) -> Option<Entry> {
    let trimmed = text.trim_matches(' ');
    if let Some(entry) = read_iso_date(trimmed) {
        return Some(entry);
    }

    let entry = match trimmed.split_once('T') {
        Some((day, time)) if day.bytes().last().is_some_and(|last| last.is_ascii_digit()) => {
            read_entry(&format!("{day} {time}"), conventions)
        }
        _ => read_entry(trimmed, conventions),
    };

    entry.filter(|found| found.format.is_date() || found.format.is_time())
}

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

const fn boolean(text: &str) -> Option<bool> {
    if text.eq_ignore_ascii_case("true") {
        Some(true)
    } else if text.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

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

fn word(text: &str) -> Option<FieldValue> {
    match text.as_bytes().first()? {
        b't' | b'T' | b'f' | b'F' => boolean(text).map(FieldValue::Boolean),
        b'#' => ERRORS
            .into_iter()
            .find(|error| text.eq_ignore_ascii_case(error.shown_text()))
            .map(FieldValue::Error),
        _ => None,
    }
}

/// Excel keeps a longer number as text; a formula may be longer.
const LONGEST_NUMBER: usize = 255;

fn like_excel(text: &str, conventions: &Conventions) -> FieldValue {
    if let Some(value) = word(text) {
        return value;
    }

    let may_be_number = may_start_entry(text, conventions)
        && has_digit(text)
        && (text.len() <= LONGEST_NUMBER || text.encode_utf16().count() <= LONGEST_NUMBER);
    if let Some(entry) = may_be_number
        .then(|| read_entry(text, conventions))
        .flatten()
    {
        return FieldValue::Entry(entry);
    }

    if starts_formula(text) {
        return FieldValue::Formula;
    }

    FieldValue::Text
}

/// `@SUM(1)` is a formula, as in Lotus 1-2-3; `@name` is text.
fn starts_formula(text: &str) -> bool {
    match text.split_at_checked(1) {
        Some(("=" | "+" | "-", rest)) => !rest.is_empty(),
        Some(("@", rest)) => rest.split_once('(').is_some_and(|(name, _)| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|part| part.is_alphanumeric() || matches!(part, '.' | '_'))
        }),
        _ => false,
    }
}

/// Excel also reads the digits of other scripts.
fn has_digit(text: &str) -> bool {
    text.bytes()
        .any(|byte| byte.is_ascii_digit() || !byte.is_ascii())
}

fn keep_identifiers(text: &str, conventions: &Conventions) -> FieldValue {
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
            .filter(|entry| is_unmistakable(trimmed, entry.format, conventions))
            .map_or(FieldValue::Text, FieldValue::Entry),
    }
}

/// Digits that a number would lose. One makes the whole column text, so that
/// `00123` and `10123` stay the same kind of value.
pub(crate) fn is_identifier(text: &str, conventions: &Conventions) -> bool {
    shape(text.trim_matches(' '), conventions) == Shape::Identifier
}

const EXACT_DIGITS: usize = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// An optional `-`, exponent and `%`.
    Number,

    /// Such as `00123`, 16 digits, `+15551234` or the part number `2E3`.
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
    // `0012.5` stays text on its own, without its column.
    let keeps_digits = bytes.first() != Some(&b'+') && !is_padded && whole <= EXACT_DIGITS;
    if ends && keeps_digits {
        Shape::Number
    } else {
        Shape::Other
    }
}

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

        // Dividing by 100 would round a second time.
        (format!("{percent}e-2").parse::<f64>().ok()?, format)
    } else {
        let format = if has_exponent {
            EntryFormat::Scientific
        } else {
            EntryFormat::General
        };

        (decimal.parse::<f64>().ok()?, format)
    };

    number.is_finite().then_some(Entry {
        number: number + 0.0,
        format,
    })
}

/// Excel reads `3,14159` as 314159, but it is a decimal of another locale.
fn groups_by_thousands(text: &str, conventions: &Conventions) -> bool {
    let Some(number) = conventions.us_number(text) else {
        return true;
    };

    let whole = number.split('.').next().unwrap_or_default();
    let Some((first, others)) = whole.split_once(',') else {
        return true;
    };

    let digits = |group: &str| group.bytes().take_while(u8::is_ascii_digit).count();
    let leading = first.trim_start_matches(|sign: char| !sign.is_ascii_digit());
    (1..=3).contains(&digits(leading))
        && !leading.starts_with('0')
        && others.split(',').all(|group| digits(group) == 3)
}

/// `1/2` and `Jan-26` have no year, `4:3` is a ratio, `(5)` a list number.
fn is_unmistakable(text: &str, format: EntryFormat, conventions: &Conventions) -> bool {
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
        | EntryFormat::EuroAfterDecimals
        | EntryFormat::OwnBefore
        | EntryFormat::OwnBeforeDecimals
        | EntryFormat::OwnAfter
        | EntryFormat::OwnAfterDecimals => {
            !text.starts_with('+') && groups_by_thousands(text, conventions)
        }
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
mod tests;
