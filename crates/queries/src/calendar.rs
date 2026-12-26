//! ISO 8601 calendar text for the two schema formats; day counts use the proleptic Gregorian calendar.
//!
//! Only `YYYY-MM-DD` and `YYYY-MM-DDTHH:MM:SS[.fraction]` are accepted, so a refresh never
//! depends on a locale or a guessed layout.

use std::fmt::Write;

use sheetwrite_base::calendar::civil_from_days;
use sheetwrite_base::calendar::days_from_civil;
use sheetwrite_base::calendar::days_in_month;
use sheetwrite_base::calendar::YearMonthDay;

const MICROS_PER_SECOND: i64 = 1_000_000;
const MICROS_PER_MILLI: i64 = 1_000;
const SECONDS_PER_DAY: i64 = 86_400;
const SECONDS_PER_HOUR: i64 = 3_600;
const SECONDS_PER_MINUTE: i64 = 60;
const MAX_FRACTION_DIGITS: usize = 9;
const MICRO_DIGITS: usize = 6;
const DATE_LENGTH: usize = 10;
const TIME_LENGTH: usize = 8;
const MAX_FOUR_DIGIT_YEAR: i64 = 9_999;

/// Exactly `count` ASCII digits; signs, spaces and other widths are rejected.
fn digits(bytes: &[u8], start: usize, count: usize) -> Option<u32> {
    let mut value = 0u32;

    for byte in bytes.get(start..start.checked_add(count)?)? {
        if !byte.is_ascii_digit() {
            return None;
        }

        value = value * 10 + u32::from(byte - b'0');
    }

    Some(value)
}

fn date_days(bytes: &[u8]) -> Option<i64> {
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }

    let year = i64::from(digits(bytes, 0, 4)?);
    let month = i64::from(digits(bytes, 5, 2)?);
    let day = i64::from(digits(bytes, 8, 2)?);

    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }

    Some(days_from_civil(year, month, day))
}

pub(crate) fn date_from_text(value: &str) -> Option<i32> {
    let bytes = value.as_bytes();
    if bytes.len() != DATE_LENGTH {
        return None;
    }

    i32::try_from(date_days(bytes)?).ok()
}

/// Timestamps use microseconds without a zone; digits beyond microseconds are truncated.
pub(crate) fn datetime_from_text(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.get(DATE_LENGTH) != Some(&b'T') {
        return None;
    }

    let days = date_days(bytes.get(..DATE_LENGTH)?)?;
    let time = DATE_LENGTH + 1;
    if bytes.get(time + 2) != Some(&b':') || bytes.get(time + 5) != Some(&b':') {
        return None;
    }

    let hour = i64::from(digits(bytes, time, 2)?);
    let minute = i64::from(digits(bytes, time + 3, 2)?);
    let second = i64::from(digits(bytes, time + 6, 2)?);
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }

    let fraction = bytes.get(time + TIME_LENGTH..)?;
    let micros = fraction_micros(fraction)?;
    let seconds =
        days * SECONDS_PER_DAY + hour * SECONDS_PER_HOUR + minute * SECONDS_PER_MINUTE + second;

    seconds.checked_mul(MICROS_PER_SECOND)?.checked_add(micros)
}

fn fraction_micros(fraction: &[u8]) -> Option<i64> {
    let Some((&b'.', digits)) = fraction.split_first() else {
        return fraction.is_empty().then_some(0);
    };

    if digits.is_empty() || digits.len() > MAX_FRACTION_DIGITS {
        return None;
    }

    let mut micros = 0i64;
    for (index, byte) in digits.iter().enumerate() {
        if !byte.is_ascii_digit() {
            return None;
        }

        if index < MICRO_DIGITS {
            micros = micros * 10 + i64::from(byte - b'0');
        }
    }

    for _ in digits.len()..MICRO_DIGITS {
        micros *= 10;
    }

    Some(micros)
}

fn write_date(text: &mut String, days: i64) -> Option<()> {
    let YearMonthDay { year, month, day } = civil_from_days(days);

    // ISO 8601 expanded years carry a sign outside the four-digit range.
    if (0..=MAX_FOUR_DIGIT_YEAR).contains(&year) {
        write!(text, "{year:04}-{month:02}-{day:02}").ok()
    } else if year > MAX_FOUR_DIGIT_YEAR {
        write!(text, "+{year}-{month:02}-{day:02}").ok()
    } else {
        write!(text, "-{:04}-{month:02}-{day:02}", year.unsigned_abs()).ok()
    }
}

pub(crate) fn format_date(days: i32) -> Option<String> {
    let mut text = String::with_capacity(DATE_LENGTH);
    write_date(&mut text, i64::from(days))?;

    Some(text)
}

/// Invariant text with the shortest of zero, three or six fraction digits.
pub(crate) fn format_datetime(micros: i64) -> Option<String> {
    let seconds = micros.div_euclid(MICROS_PER_SECOND);
    let fraction = micros.rem_euclid(MICROS_PER_SECOND);
    let days = seconds.div_euclid(SECONDS_PER_DAY);
    let second_of_day = seconds.rem_euclid(SECONDS_PER_DAY);
    let mut text = String::with_capacity(DATE_LENGTH + 1 + TIME_LENGTH + 1 + MICRO_DIGITS);

    write_date(&mut text, days)?;
    write!(
        text,
        "T{:02}:{:02}:{:02}",
        second_of_day.div_euclid(SECONDS_PER_HOUR),
        second_of_day
            .rem_euclid(SECONDS_PER_HOUR)
            .div_euclid(SECONDS_PER_MINUTE),
        second_of_day.rem_euclid(SECONDS_PER_MINUTE),
    )
    .ok()?;

    if fraction == 0 {
        return Some(text);
    }

    if fraction.rem_euclid(MICROS_PER_MILLI) == 0 {
        write!(text, ".{:03}", fraction.div_euclid(MICROS_PER_MILLI)).ok()?;
    } else {
        write!(text, ".{fraction:06}").ok()?;
    }

    Some(text)
}

#[cfg(test)]
mod tests;
