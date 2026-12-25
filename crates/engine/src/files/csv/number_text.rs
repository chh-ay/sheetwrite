//! Numbers as text that reads back as the same number, in Excel's en-US forms.

use std::fmt::Write;

use crate::convert::{excel_integer, usize_from_u32};
use crate::eval::excel_date_parts;
use crate::eval::number_format::{date_kind, DateKind};
use crate::float_text::{shortest_digits, Digits, NumberText};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NumberForm {
    Decimal,
    Percent,
    Date,
    Time,
}

impl NumberForm {
    pub(crate) fn of_code(code: &str) -> Self {
        match date_kind(code) {
            Some(DateKind::Date) => Self::Date,
            Some(DateKind::Time) => Self::Time,
            None if code.contains('%') => Self::Percent,
            None => Self::Decimal,
        }
    }
}

/// Falls back to a decimal for a date outside 1900 to 9999 or a negative time.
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

/// Longer whole numbers would read back as identifiers.
const PLAIN_MAX: f64 = 1e15;
const PLAIN_MIN: f64 = 1e-5;

fn push_decimal(text: &mut String, number: f64) {
    let magnitude = number.abs();
    if magnitude != 0.0 && !(PLAIN_MIN..PLAIN_MAX).contains(&magnitude) {
        push_exponent(text, number);
        return;
    }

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
    _ = write!(text, "E{sign}{:02}", exponent.unsigned_abs());
}

/// Moves the decimal point, because multiplying by 100 would round.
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
    // Digits before the point.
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
            let zeros = usize_from_u32((exponent + 3).unsigned_abs());
            text.extend(std::iter::repeat_n('0', zeros));
            text.push_str(&all);
        }
    }

    text.push('%');
    true
}

const MILLISECONDS_PER_DAY: f64 = 86_400_000.0;
const MILLISECONDS_PER_HOUR: i64 = 3_600_000;

/// 9999-12-31 is the last date.
const DATE_END: f64 = 2_958_466.0;
const TIME_END: f64 = 416.0;

/// To the millisecond.
fn push_date(text: &mut String, number: f64) -> bool {
    if !(1.0..DATE_END).contains(&number) {
        return false;
    }

    let mut day = number.floor();
    let mut milliseconds = ((number - day) * MILLISECONDS_PER_DAY).round();
    if milliseconds >= MILLISECONDS_PER_DAY {
        day += 1.0;
        milliseconds = 0.0;
    }

    let Some(date) = excel_date_parts(day).filter(|_| day < DATE_END) else {
        return false;
    };
    _ = write!(text, "{:04}-{:02}-{:02}", date.year, date.month, date.day);
    if milliseconds > 0.0 {
        text.push(' ');
        push_clock(text, milliseconds);
    }

    true
}

fn push_time(text: &mut String, number: f64) -> bool {
    if !(0.0..TIME_END).contains(&number) {
        return false;
    }

    push_clock(text, (number * MILLISECONDS_PER_DAY).round());
    true
}

/// `03:04:05`, `27:00:00` or `03:04:05.678`.
fn push_clock(text: &mut String, time: f64) {
    // Both callers' ranges are far inside i64's.
    let milliseconds = excel_integer(time).unwrap_or_default();

    let hours = milliseconds.div_euclid(MILLISECONDS_PER_HOUR);
    let minutes = milliseconds.div_euclid(60_000).rem_euclid(60);
    let seconds = milliseconds.div_euclid(1000).rem_euclid(60);
    _ = write!(text, "{hours:02}:{minutes:02}:{seconds:02}");

    let rest = milliseconds.rem_euclid(1000);
    if rest > 0 {
        _ = write!(text, ".{rest:03}");
    }
}
