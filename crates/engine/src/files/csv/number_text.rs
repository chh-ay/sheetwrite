//! A stored number as text that reads back as the same number, in Excel's
//! en-US forms: `12.5`, `1.5E-7`, `12.5%`, `2024-01-02 03:04:05`.

use std::fmt::Write;

use crate::eval::excel_date_parts;
use crate::eval::number_locale::{date_kind, DateKind};
use crate::float_text::{shortest_digits, Digits, NumberText};

/// How a cell's number format makes its number read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NumberForm {
    Decimal,
    Percent,
    Date,
    Time,
}

impl NumberForm {
    /// The form of numbers shown with the format `code`.
    pub(crate) fn of_code(code: &str) -> Self {
        match date_kind(code) {
            Some(DateKind::Date) => Self::Date,
            Some(DateKind::Time) => Self::Time,
            None if code.contains('%') => Self::Percent,
            None => Self::Decimal,
        }
    }
}

/// Appends `number` in `form`, or as a decimal where the form can't hold it:
/// a date outside 1900 to 9999, a negative time.
pub(crate) fn push_number(text: &mut String, number: f64, form: NumberForm) {
    let is_written = match form {
        NumberForm::Decimal => false,
        NumberForm::Percent => push_percent(text, number),
        NumberForm::Date => push_date(text, number),
        NumberForm::Time => push_time(text, number),
    };
    if !is_written {
        push_decimal(text, number);
    }
}

/// Whole numbers from here on would read back as identifiers, and Excel
/// keeps 15 digits.
const PLAIN_MAX: f64 = 1e15;
const PLAIN_MIN: f64 = 1e-5;

fn push_decimal(text: &mut String, number: f64) {
    let magnitude = number.abs();
    if magnitude != 0.0 && !(PLAIN_MIN..PLAIN_MAX).contains(&magnitude) {
        push_exponent(text, number);
        return;
    }
    // `-0` is 0 in a cell.
    text.push_str(NumberText::of(number + 0.0).as_str());
}

fn push_exponent(text: &mut String, number: f64) {
    let Digits { digits, exponent } = shortest_digits(number.abs());
    if number < 0.0 {
        text.push('-');
    }
    let all = digits.to_string();
    let (first, rest) = all.split_at(1);
    text.push_str(first);
    if !rest.is_empty() {
        text.push('.');
        text.push_str(rest);
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    // Writing to a `String` never fails.
    _ = write!(text, "E{sign}{:02}", exponent.unsigned_abs());
}

/// Moves the decimal point, which keeps every digit, where multiplying by
/// 100 would round.
fn push_percent(text: &mut String, number: f64) -> bool {
    let magnitude = number.abs();
    if magnitude != 0.0 && !(PLAIN_MIN..PLAIN_MAX / 100.0).contains(&magnitude) {
        return false;
    }
    if number < 0.0 {
        text.push('-');
    }
    if magnitude == 0.0 {
        text.push_str("0%");
        return true;
    }
    let Digits { digits, exponent } = shortest_digits(magnitude);
    let all = digits.to_string();
    // Digits before the point: `exponent + 1` for the number, two more here.
    match usize::try_from(exponent + 3) {
        Ok(whole) if whole >= all.len() => {
            text.push_str(&all);
            text.extend(std::iter::repeat_n('0', whole - all.len()));
        }
        Ok(whole) if whole > 0 => {
            let (before, after) = all.split_at(whole);
            text.push_str(before);
            text.push('.');
            text.push_str(after);
        }
        _ => {
            text.push_str("0.");
            let zeros = (exponent + 3).unsigned_abs() as usize;
            text.extend(std::iter::repeat_n('0', zeros));
            text.push_str(&all);
        }
    }
    text.push('%');
    true
}

const MILLISECONDS_PER_DAY: f64 = 86_400_000.0;
const MILLISECONDS_PER_HOUR: u64 = 3_600_000;
/// The serial after 9999-12-31.
const DATE_END: f64 = 2_958_466.0;
/// Excel reads times below this many days (10,000 hours).
const TIME_END: f64 = 416.0;

/// `2024-01-02`, with the time when there is one, to the millisecond.
fn push_date(text: &mut String, number: f64) -> bool {
    if !(1.0..DATE_END).contains(&number) {
        return false;
    }
    let mut day = number.floor();
    let mut milliseconds = ((number - day) * MILLISECONDS_PER_DAY).round() as u64;
    if milliseconds >= MILLISECONDS_PER_DAY as u64 {
        day += 1.0;
        milliseconds = 0;
    }
    let Some(date) = excel_date_parts(day).filter(|_| day < DATE_END) else {
        return false;
    };
    _ = write!(text, "{:04}-{:02}-{:02}", date.year, date.month, date.day);
    if milliseconds > 0 {
        text.push(' ');
        push_clock(text, milliseconds);
    }
    true
}

fn push_time(text: &mut String, number: f64) -> bool {
    if !(0.0..TIME_END).contains(&number) {
        return false;
    }
    push_clock(text, (number * MILLISECONDS_PER_DAY).round() as u64);
    true
}

/// `03:04:05`, `27:00:00` or `03:04:05.678`.
fn push_clock(text: &mut String, milliseconds: u64) {
    let hours = milliseconds.div_euclid(MILLISECONDS_PER_HOUR);
    let minutes = milliseconds.div_euclid(60_000) % 60;
    let seconds = milliseconds.div_euclid(1000) % 60;
    _ = write!(text, "{hours:02}:{minutes:02}:{seconds:02}");
    let rest = milliseconds % 1000;
    if rest > 0 {
        _ = write!(text, ".{rest:03}");
    }
}
