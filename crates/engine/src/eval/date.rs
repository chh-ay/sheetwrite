//! Excel serial date conversion, parsing, and formatting.

use crate::calc::Func;
use crate::convert::div_floor;
use crate::convert::{div_floor_nonnegative, rem_floor_nonnegative};
use crate::types::FormulaError;
use crate::types::{EvalResult, Value};

use super::functions::{
    bool_arg, integer_arg, number_arg, require_arity, text_arg, FuncAccumulator,
};
use super::number_locale::Shown;
use super::value::{number_from_text, number_from_value};

const UNIX_EPOCH_SERIAL: i64 = 25_569;
const SECONDS_PER_DAY: i64 = 86_400;
const MIN_SUPPORTED_SERIAL: i64 = -693_960;
const MAX_DATE_SERIAL: i64 = 2_958_465;
const MAX_DATE_SCAN: usize = MAX_DATE_SERIAL as usize + 1;
const MAX_TIME_COMPONENT: i64 = 32_767;
const MILLISECONDS_PER_DAY: f64 = (SECONDS_PER_DAY * 1_000) as f64;

/// A calendar date. Excel's dates include day 0 of January 1900 and
/// February 29, 1900, which no calendar has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct YearMonthDay {
    pub(crate) year: i64,
    pub(crate) month: i64,
    pub(crate) day: i64,
}

/// The host's current instant as a UTC serial, the conversion the TypeScript
/// store uses for `recalculateVolatile`, so both clocks agree to the
/// millisecond in every host timezone.
#[cfg(target_arch = "wasm32")]
pub(super) fn host_clock_serial() -> f64 {
    js_sys::Date::now() / MILLISECONDS_PER_DAY + UNIX_EPOCH_SERIAL as f64
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn host_clock_serial() -> f64 {
    // A clock set before 1970 reads as the Unix epoch.
    let milliseconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    milliseconds as f64 / MILLISECONDS_PER_DAY + UNIX_EPOCH_SERIAL as f64
}

/// The days from 1970-01-01 to a date of the real (proleptic Gregorian)
/// calendar, which has no February 29, 1900.
pub(super) fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = div_floor_nonnegative(153 * shifted_month + 2, 5) + day - 1;
    let day_of_era = year_of_era * 365 + div_floor_nonnegative(year_of_era, 4)
        - div_floor_nonnegative(year_of_era, 100)
        + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> YearMonthDay {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = div_floor_nonnegative(
        day_of_era - div_floor_nonnegative(day_of_era, 1_460)
            + div_floor_nonnegative(day_of_era, 36_524)
            - div_floor_nonnegative(day_of_era, 146_096),
        365,
    );
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era
        - (365 * year_of_era + div_floor_nonnegative(year_of_era, 4)
            - div_floor_nonnegative(year_of_era, 100));
    let shifted_month = div_floor_nonnegative(5 * day_of_year + 2, 153);
    let day = day_of_year - div_floor_nonnegative(153 * shifted_month + 2, 5) + 1;
    let month = shifted_month + if shifted_month < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    YearMonthDay { year, month, day }
}

/// The serial of a date, as `DATE` builds it: a month or day out of range
/// rolls into the next; `#NUM!` outside the years 0–9999.
pub(crate) fn date_serial(mut year: i64, month: i64, day: i64) -> Result<f64, FormulaError> {
    if (0..=1899).contains(&year) {
        year += 1900;
    }
    let month_offset = month.checked_sub(1).ok_or(FormulaError::Num)?;
    let total_months = year
        .checked_mul(12)
        .and_then(|value| value.checked_add(month_offset))
        .ok_or(FormulaError::Num)?;
    let normalized_year = total_months.div_euclid(12);
    if !(0..=9999).contains(&normalized_year) {
        return Err(FormulaError::Num);
    }
    let normalized_month = total_months.rem_euclid(12) + 1;
    let first_day = days_from_civil(normalized_year, normalized_month, 1);
    let mut first_serial = first_day + UNIX_EPOCH_SERIAL;
    if (normalized_year, normalized_month) <= (1900, 2) {
        first_serial -= 1;
    }
    let day_offset = day.checked_sub(1).ok_or(FormulaError::Num)?;
    let serial = first_serial
        .checked_add(day_offset)
        .ok_or(FormulaError::Num)?;
    let result_year = date_parts(serial as f64).ok_or(FormulaError::Num)?.year;
    if !(0..=9999).contains(&result_year) {
        return Err(FormulaError::Num);
    }
    Ok(serial as f64)
}

/// The year, month and day of a serial; `None` outside Excel's dates.
pub(crate) fn date_parts(serial: f64) -> Option<YearMonthDay> {
    if !serial.is_finite() {
        return None;
    }
    let days = serial.floor();
    if !(MIN_SUPPORTED_SERIAL as f64..=MAX_DATE_SERIAL as f64).contains(&days) {
        return None;
    }
    if days == 60.0 {
        return Some(YearMonthDay {
            year: 1900,
            month: 2,
            day: 29,
        });
    }
    let offset = if days < 60.0 {
        UNIX_EPOCH_SERIAL - 1
    } else {
        UNIX_EPOCH_SERIAL
    };
    let parts = civil_from_days(days as i64 - offset);
    (0..=9999).contains(&parts.year).then_some(parts)
}

/// The year, month and day that YEAR, MONTH, DAY and date formats give a
/// serial. Excel's calendar starts at serial 0, shown as 1900-01-00, and a
/// negative serial is not a date.
pub(crate) fn excel_date_parts(serial: f64) -> Option<YearMonthDay> {
    if serial.is_nan() || serial < 0.0 {
        return None;
    }
    if serial < 1.0 {
        return Some(YearMonthDay {
            year: 1900,
            month: 1,
            day: 0,
        });
    }
    date_parts(serial)
}

fn exact_date(year: i64, month: i64, day: i64) -> Option<f64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let serial = date_serial(year, month, day).ok()?;
    (date_parts(serial) == Some(YearMonthDay { year, month, day })).then_some(serial)
}

/// The date at the start of `text`, before any time after a space or `T`, as
/// `DATEVALUE` reads it.
pub(super) fn parse_date_value(text: &str) -> Option<f64> {
    parse_date(text.trim().split(['T', ' ']).next()?)
}

/// A date that is the whole of `date` (`2024-01-31`, `1/31/2024`, `31/1/2024`).
pub(super) fn parse_date(date: &str) -> Option<f64> {
    if let Some((year, rest)) = date.split_once('-') {
        let (month, day) = rest.split_once('-')?;
        return exact_date(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
    }
    let mut parts = date.split('/');
    let first: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next()?.parse().ok()?;
    let year: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let (month, day) = if first > 12 && second <= 12 {
        (second, first)
    } else if first <= 12 {
        (first, second)
    } else {
        return None;
    };
    exact_date(year, month, day)
}

/// A time read from text, and the serial of the date before it, if any.
pub(super) struct DateAndTime {
    pub(super) date: Option<f64>,
    /// The time as a fraction of a day.
    pub(super) time: f64,
}

/// A time (`13:30`, `1:30:15 PM`), alone or after a date and a space or `T`:
/// the date's serial, if any, and the time as a fraction of a day.
pub(super) fn parse_time_with_date(text: &str) -> Option<DateAndTime> {
    let mut raw = text.trim();
    let mut meridiem = None;
    if raw.len() >= 2 {
        if let Some(suffix) = raw.get(raw.len() - 2..) {
            if suffix.eq_ignore_ascii_case("am") || suffix.eq_ignore_ascii_case("pm") {
                meridiem = Some(suffix.eq_ignore_ascii_case("pm"));
                raw = raw.get(..raw.len() - 2)?.trim_end();
            }
        }
    }
    let (date, time) = if let Some(separator) = raw.rfind(['T', ' ']) {
        let prefix = raw.get(..separator)?.trim();
        if prefix.is_empty() || prefix.contains('T') || prefix.chars().any(char::is_whitespace) {
            return None;
        }
        (
            Some(parse_date(prefix)?),
            raw.get(separator + 1..)?.trim_start(),
        )
    } else {
        (None, raw)
    };
    let mut parts = time.split(':');
    let mut hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: f64 = match parts.next() {
        Some(second) => second.parse().ok()?,
        None => 0.0,
    };
    if parts.next().is_some() || !(0..60).contains(&minute) || !(0.0..60.0).contains(&second) {
        return None;
    }
    match meridiem {
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = rem_floor_nonnegative(hour, 12);
            if pm {
                hour += 12;
            }
        }
        None if !(0..24).contains(&hour) => return None,
        None => {}
    }
    let fraction = (hour as f64 * 3_600.0 + minute as f64 * 60.0 + second) / SECONDS_PER_DAY as f64;
    Some(DateAndTime {
        date,
        time: fraction,
    })
}

fn temporal_serial(value: &Value) -> Result<f64, FormulaError> {
    let serial = match value {
        Value::Text(text) => number_from_text(text)?,
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
            number_from_value(value)?
        }
    };
    if serial.is_finite() && serial >= 0.0 {
        Ok(serial)
    } else {
        Err(FormulaError::Num)
    }
}

fn serial_date_arg(values: &FuncAccumulator, index: usize) -> Result<i64, FormulaError> {
    let value = values.arg_value(index).ok_or(FormulaError::Value)?;
    let number = match value {
        Value::Text(text) => number_from_text(text)?,
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
            number_from_value(value)?
        }
    };
    if !number.is_finite() {
        return Err(FormulaError::Num);
    }
    let serial = number.floor();
    if !(0.0..=MAX_DATE_SERIAL as f64).contains(&serial) {
        return Err(FormulaError::Num);
    }
    Ok(serial as i64)
}

/// The month names end to end, with where each ends: one byte string and a
/// table of ends take less engine size than an array of string slices.
const MONTH_NAMES: &[u8] =
    b"JanuaryFebruaryMarchAprilMayJuneJulyAugustSeptemberOctoberNovemberDecember";
const MONTH_NAME_ENDS: [u8; 13] = [0, 7, 15, 20, 25, 28, 32, 36, 42, 51, 58, 66, 74];
/// The weekday names from Sunday, stored as [`MONTH_NAMES`] is.
const WEEKDAY_NAMES: &[u8] = b"SundayMondayTuesdayWednesdayThursdayFridaySaturday";
const WEEKDAY_NAME_ENDS: [u8; 8] = [0, 6, 12, 19, 28, 36, 42, 50];

/// Name `index` of `names`, whose ends `ends` lists.
fn packed_name(names: &'static [u8], ends: &[u8], index: usize) -> &'static [u8] {
    &names[usize::from(ends[index])..usize::from(ends[index + 1])]
}

/// Writes `number` in decimal with zeros in front up to `width` digits, at
/// most [`MAX_PADDED_DIGITS`]. It writes the digits itself: the formatting
/// machinery would add to the engine's size.
fn push_padded(shown: &mut Vec<u8>, number: u64, width: usize) {
    let mut digits = [b'0'; MAX_PADDED_DIGITS];
    let mut start = MAX_PADDED_DIGITS;
    let mut rest = number;
    while rest > 0 || start == MAX_PADDED_DIGITS {
        start -= 1;
        digits[start] = b'0' + (rest % 10) as u8;
        rest /= 10;
    }
    let first = start.min(MAX_PADDED_DIGITS - width.min(MAX_PADDED_DIGITS));
    shown.extend_from_slice(&digits[first..]);
}

/// Excel shows at most three digits of a second's fraction (`ss.000`).
const MAX_SECOND_DIGITS: usize = 3;
/// Room for the 20 digits of the largest `u64` and a few padding zeros.
const MAX_PADDED_DIGITS: usize = 24;
/// Date and time codes up to this length lowercase without an allocation.
const SHORT_CODE_LEN: usize = 32;
/// Room in the result beyond the code's length, for names longer than
/// their codes (`mmmm` shows `September`), so the result rarely grows.
const SHOWN_EXTRA_LEN: usize = 16;
const SECONDS_PER_HOUR: u64 = 3_600;
const SECONDS_PER_MINUTE: u64 = 60;

/// Bytes that start a date or time code, quoted text, an escape or a
/// bracket. A run of other bytes is literal text.
const CODE_BYTES: &[u8] = b"ymdhsa.[\"\\_*/";

/// Whether the next date or time code in `rest` is a second, which makes
/// an `m` before it minutes.
fn second_follows(rest: &[u8]) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    for &byte in rest {
        match byte {
            _ if escaped => escaped = false,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'\\' => escaped = true,
            b's' => return true,
            b'y' | b'm' | b'd' | b'h' => return false,
            _ => {}
        }
    }
    false
}

/// The length of `am/pm` at the start of a lowercase code.
const AM_PM_LEN: usize = 5;

/// The length of `am/pm` or `a/p` at the start of a lowercase code, or 0.
fn meridiem_len(rest: &[u8]) -> usize {
    if rest.starts_with(b"am/pm") {
        AM_PM_LEN
    } else if rest.starts_with(b"a/p") {
        3
    } else {
        0
    }
}

/// The seconds in one unit of an elapsed-time bracket such as `[h]`, `[mm]`
/// or `[ss]`; 0 for any other bracket, such as a color or a condition.
fn elapsed_unit(unit: &[u8]) -> u64 {
    let seconds = match unit.first() {
        Some(b'h') => SECONDS_PER_HOUR,
        Some(b'm') => SECONDS_PER_MINUTE,
        Some(b's') => 1,
        _ => return 0,
    };
    if unit.iter().all(|&byte| byte == unit[0]) {
        seconds
    } else {
        0
    }
}

/// The month and weekday names a date shows, full and abbreviated.
struct DateNames<'a> {
    month: &'a str,
    month_abbreviation: &'a str,
    weekday: &'a str,
    weekday_abbreviation: &'a str,
}

/// The names of `month` (from 1) and of the weekday of day `days` in the
/// locale `locale` picks for `section`; US English's packed names without one.
fn date_names<'a>(locale: &'a Shown<'_>, section: &str, month: i64, days: u64) -> DateNames<'a> {
    let month_index = month as usize - 1;
    // Serial 1 was a Sunday in Excel's count.
    let weekday = ((days + 6) % 7) as usize;
    if let Some(names) = locale.names_for(section) {
        return DateNames {
            month: &names.month_names[month_index],
            month_abbreviation: &names.month_abbreviations[month_index],
            weekday: &names.day_names[weekday],
            weekday_abbreviation: &names.day_abbreviations[weekday],
        };
    }
    // The packed names are ASCII, so their bytes are UTF-8.
    let english = |names, ends: &[u8], index| {
        std::str::from_utf8(packed_name(names, ends, index)).unwrap_or_default()
    };
    let month_name = english(MONTH_NAMES, &MONTH_NAME_ENDS, month_index);
    let weekday_name = english(WEEKDAY_NAMES, &WEEKDAY_NAME_ENDS, weekday);
    DateNames {
        month: month_name,
        month_abbreviation: &month_name[..3],
        weekday: weekday_name,
        weekday_abbreviation: &weekday_name[..3],
    }
}

/// The name that `run` letters `m` or `d` show: `mmm`, `mmmm`, `mmmmm`,
/// `ddd` or `dddd`.
fn date_name<'a>(byte: u8, run: usize, names: &DateNames<'a>) -> &'a [u8] {
    let first_letter = names.month.chars().next().map_or(0, char::len_utf8);
    match (byte, run) {
        (b'm', 3) => names.month_abbreviation.as_bytes(),
        (b'm', 5) => &names.month.as_bytes()[..first_letter],
        (b'm', _) => names.month.as_bytes(),
        (_, 3) => names.weekday_abbreviation.as_bytes(),
        _ => names.weekday.as_bytes(),
    }
}

/// The text at `index` of a date or time section that shows no number, and
/// how many bytes it takes: `AM`/`PM` in capitals however `am/pm` is
/// written, `A/P` as the code spells each letter (verified in Excel
/// 16.0.20625), quoted
/// text, an escaped character, padding, or a run of bytes that start no
/// code. `code` is `section` in lowercase; both are UTF-8, and every cut
/// falls between characters, so the text stays UTF-8.
fn text_part<'s>(
    section: &'s [u8],
    code: &[u8],
    index: usize,
    is_before_noon: bool,
    date_separator: &'s [u8],
) -> (&'s [u8], usize) {
    // The end of the character after this byte: its continuation bytes
    // start with the bits `10`.
    let continuation = code.get(index + 2..).map_or(0, |rest| {
        rest.iter()
            .take_while(|&&byte| (byte & 0xC0) == 0x80)
            .count()
    });
    let next_end = (index + 2 + continuation).min(code.len());
    let meridiem = meridiem_len(&code[index..]);
    let (shown, used) = match code[index] {
        b'a' if meridiem == AM_PM_LEN => {
            return (if is_before_noon { b"AM" } else { b"PM" }, meridiem);
        }
        b'a' if meridiem > 0 => {
            let split = index + div_floor(meridiem, 2);
            if is_before_noon {
                (index..split, meridiem)
            } else {
                (split + 1..index + meridiem, meridiem)
            }
        }
        b'"' => {
            let end = code[index + 1..]
                .iter()
                .position(|&byte| byte == b'"')
                .map_or(code.len(), |close| index + 1 + close);
            (index + 1..end, (end + 1).min(code.len()) - index)
        }
        b'\\' => ((index + 1).min(next_end)..next_end, next_end - index),
        b'_' => return (b" ", next_end - index),
        // `/` is the locale's date separator (`.` in de-DE).
        b'/' => return (date_separator, 1),
        b'*' => (index..index, next_end - index),
        _ => {
            let length = code[index + 1..]
                .iter()
                .position(|next| CODE_BYTES.contains(next))
                .map_or(code.len() - index, |offset| offset + 1);
            (index..index + length, length)
        }
    };
    (&section[shown], used)
}

/// How many times the byte at `index` repeats from there.
fn run_len(code: &[u8], index: usize) -> usize {
    code[index..]
        .iter()
        .take_while(|&&next| next == code[index])
        .count()
}

/// Excel's last date, 31 December 9999, as a day count.
const LAST_DAY: u64 = MAX_DATE_SERIAL as u64;

/// `section` in lowercase, in `short` when it fits so that the usual short
/// code needs no allocation. Lowercase only changes ASCII letters, so its
/// byte positions are the section's: codes match on the lowercase bytes,
/// literal text copies from `section`.
fn lowercase<'b>(
    section: &str,
    short: &'b mut [u8; SHORT_CODE_LEN],
    long: &'b mut Vec<u8>,
) -> &'b [u8] {
    if let Some(stack) = short.get_mut(..section.len()) {
        stack.copy_from_slice(section.as_bytes());
        stack.make_ascii_lowercase();
        return stack;
    }
    *long = section.as_bytes().to_ascii_lowercase();
    long
}

/// `serial` shown with a date or time format section, as TEXT shows it;
/// `Ok(None)` when the section has no date or time code. A negative serial,
/// or one that rounds past 31 December 9999, is `#VALUE!`, as in Excel,
/// whose cell fills with `#` instead (read off in Excel 16.0). `m` and `mm`
/// are minutes right after an hour or right before a second.
pub(super) fn format_date_serial(
    serial: f64,
    section: &str,
    locale: Shown<'_>,
) -> Result<Option<String>, FormulaError> {
    match date_text(serial, section, &locale) {
        None => Ok(None),
        Some((_, false)) => Err(FormulaError::Value),
        Some((text, true)) => Ok(Some(text)),
    }
}

/// The text of `serial` with a date or time section, and whether Excel can
/// show it; `None` when the section has no date or time code. An unshowable
/// serial is written as serial 0 or the last date, only to find the codes.
fn date_text(serial: f64, section: &str, locale: &Shown<'_>) -> Option<(String, bool)> {
    let written_serial = serial.max(0.0);
    let mut short = [0u8; SHORT_CODE_LEN];
    let mut long = Vec::new();
    let code = lowercase(section, &mut short, &mut long);
    // Comparing the first byte before the whole code keeps these scans cheap.
    let is_twelve_hour =
        (0..code.len()).any(|at| code[at] == b'a' && meridiem_len(&code[at..]) > 0);
    let fraction_digits = (0..code.len())
        .find(|&at| code[at] == b's' && code[at..].starts_with(b"s.0"))
        .map_or(0, |at| run_len(code, at + 2).min(MAX_SECOND_DIGITS));
    let fraction_scale = 10u64.pow(fraction_digits as u32);
    let units = (written_serial * SECONDS_PER_DAY as f64 * fraction_scale as f64).round() as u64;
    let seconds = units.div_euclid(fraction_scale);
    let days = seconds.div_euclid(SECONDS_PER_DAY as u64);
    let in_range = serial >= 0.0 && days <= LAST_DAY;
    let YearMonthDay { year, month, day } = excel_date_parts(days.min(LAST_DAY) as f64)?;
    let day_seconds = seconds % SECONDS_PER_DAY as u64;
    let hour = day_seconds.div_euclid(SECONDS_PER_HOUR);
    let names = date_names(locale, section, month, days);

    let mut shown = Vec::with_capacity(code.len() + SHOWN_EXTRA_LEN);
    let mut has_code = false;
    let mut after_hour = false;
    let mut index = 0;
    while index < code.len() {
        let byte = code[index];
        let run = run_len(code, index);
        let mut used = run;
        let mut is_code = b"ymdhs".contains(&byte);
        let mut is_hour = byte == b'h';
        let mut text: &[u8] = b"";
        let number = match byte {
            b'y' if run <= 2 => Some((year as u64 % 100, 2)),
            b'y' => Some((year as u64, 4)),
            b'm' if run <= 2 && (after_hour || second_follows(&code[index + run..])) => {
                Some((day_seconds.div_euclid(SECONDS_PER_MINUTE) % 60, run))
            }
            b'm' if run <= 2 => Some((month as u64, run)),
            b'd' if run <= 2 => Some((day as u64, run)),
            b'm' | b'd' => {
                text = date_name(byte, run, &names);
                None
            }
            b'h' if is_twelve_hour => Some(((hour + 11) % 12 + 1, run.min(2))),
            b'h' => Some((hour, run.min(2))),
            b's' => Some((day_seconds % SECONDS_PER_MINUTE, run.min(2))),
            b'.' if fraction_digits > 0 && code.get(index + 1) == Some(&b'0') => {
                text = locale.decimal().as_bytes();
                used = 1 + run_len(code, index + 1);
                Some((units % fraction_scale, fraction_digits))
            }
            b'[' => {
                let end = index + code[index..].iter().position(|&byte| byte == b']')?;
                let unit = elapsed_unit(&code[index + 1..end]);
                used = end + 1 - index;
                is_code = unit != 0;
                is_hour = unit == SECONDS_PER_HOUR;
                is_code.then(|| (seconds.div_euclid(unit), end - index - 1))
            }
            _ => {
                let separator = locale.date_separator().as_bytes();
                (text, used) = text_part(section.as_bytes(), code, index, hour < 12, separator);
                None
            }
        };
        shown.extend_from_slice(text);
        if let Some((value, width)) = number {
            push_padded(&mut shown, value, width);
        }
        if is_code {
            has_code = true;
            after_hour = is_hour;
        }
        index += used;
    }
    let text = String::from_utf8(shown).ok()?;
    has_code.then_some((text, in_range))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    if year == 1900 && month == 2 {
        return 29;
    }
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)
}

const fn is_leap_year(year: i64) -> bool {
    year == 1900 || (year % 4 == 0 && (year % 100 != 0 || year % 400 == 0))
}

/// The days of a month in the real calendar, where February 1900 has 28.
/// EDATE and EOMONTH count months this way, though serial 60 shows as
/// February 29, 1900: `EOMONTH(1,1)` and `EDATE(60,0)` are 59 (verified in
/// Excel 16.0.20625).
fn calendar_days_in_month(year: i64, month: i64) -> i64 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)
}

/// EDATE and EOMONTH. Serial 0 is 1900-01-00, so `EOMONTH(0,0)` is 31 and
/// `EDATE(0,1)` is day 0 of February, January 31.
fn add_months(serial: i64, months: i64, end_of_month: bool) -> Result<f64, FormulaError> {
    let YearMonthDay { year, month, day } =
        excel_date_parts(serial as f64).ok_or(FormulaError::Num)?;
    let total_months = year
        .checked_mul(12)
        .and_then(|value| value.checked_add(month - 1))
        .and_then(|value| value.checked_add(months))
        .ok_or(FormulaError::Num)?;
    let target_year = total_months.div_euclid(12);
    let target_month = total_months.rem_euclid(12) + 1;
    if !(0..=9999).contains(&target_year) {
        return Err(FormulaError::Num);
    }
    let month_days = calendar_days_in_month(target_year, target_month);
    let target_day = if end_of_month {
        month_days
    } else {
        day.min(month_days)
    };
    let first = exact_date(target_year, target_month, 1).ok_or(FormulaError::Num)?;
    let result = first + (target_day - 1) as f64;
    if (0.0..=MAX_DATE_SERIAL as f64).contains(&result) {
        Ok(result)
    } else {
        Err(FormulaError::Num)
    }
}

fn sunday_zero_weekday(serial: i64) -> Result<i64, FormulaError> {
    if (0..=MAX_DATE_SERIAL).contains(&serial) {
        Ok((serial + 6).rem_euclid(7))
    } else {
        Err(FormulaError::Num)
    }
}

fn weekday_number(serial: i64, return_type: i64) -> Result<i64, FormulaError> {
    let weekday = sunday_zero_weekday(serial)?;
    match return_type {
        1 => Ok(weekday + 1),
        2 | 11 => Ok((weekday - 1).rem_euclid(7) + 1),
        3 => Ok((weekday - 1).rem_euclid(7)),
        12..=17 => {
            let first_day = return_type - 10;
            Ok((weekday - first_day).rem_euclid(7) + 1)
        }
        _ => Err(FormulaError::Num),
    }
}

/// ISOWEEKNUM and WEEKNUM's return type 21. Before March 1900 Excel's
/// serials run one day behind the real calendar, which has no February 29,
/// 1900, so the week follows the weekday WEEKDAY gives: serial 1 is a Sunday
/// in week 52 of 1899, and serial 8 a Sunday in week 1 (verified in Excel
/// 16.0.20625).
pub(super) fn iso_week_number(serial: i64) -> Result<i64, FormulaError> {
    const MARCH_FIRST_1900_SERIAL: i64 = 61;
    if !(0..=MAX_DATE_SERIAL).contains(&serial) {
        return Err(FormulaError::Num);
    }
    let days = days_from_civil(1900, 3, 1) + serial - MARCH_FIRST_1900_SERIAL;
    let monday_zero = (days + 3).rem_euclid(7);
    let thursday = days + 3 - monday_zero;
    let iso_year = civil_from_days(thursday).year;
    let january_fourth = days_from_civil(iso_year, 1, 4);
    let week_one_monday = january_fourth - (january_fourth + 3).rem_euclid(7);
    Ok(div_floor_nonnegative(thursday - week_one_monday, 7) + 1)
}

fn week_number(serial: i64, return_type: i64) -> Result<i64, FormulaError> {
    if return_type == 21 {
        return iso_week_number(serial);
    }
    let first_day = match return_type {
        1 | 17 => 0,
        2 | 11 => 1,
        12..=16 => return_type - 10,
        _ => return Err(FormulaError::Num),
    };
    // Serial 0 is 1900-01-00, the day before week 1 starts on Sunday,
    // January 1, 1900, so it falls in week 0 when weeks start on Sunday.
    let year = excel_date_parts(serial as f64)
        .ok_or(FormulaError::Num)?
        .year;
    let year_start = exact_date(year, 1, 1).ok_or(FormulaError::Num)? as i64;
    let ordinal = serial - year_start;
    let offset = (sunday_zero_weekday(year_start)? - first_day).rem_euclid(7);
    Ok((ordinal + offset).div_euclid(7) + 1)
}

fn is_workday(serial: i64) -> Result<bool, FormulaError> {
    Ok(!matches!(sunday_zero_weekday(serial)?, 0 | 6))
}

fn holiday_serials(values: &FuncAccumulator, index: usize) -> Result<Vec<i64>, FormulaError> {
    let Some(entries) = values.arg(index) else {
        return Ok(Vec::new());
    };
    let mut holidays = Vec::new();
    holidays.try_reserve(entries.len())?;
    for entry in entries {
        let number = match &entry.value {
            Value::Blank => continue,
            Value::Text(text) if text.trim().is_empty() => continue,
            Value::Text(text) => number_from_text(text)?,
            Value::Error(error) => return Err(*error),
            value @ (Value::Number(_) | Value::Bool(_)) => number_from_value(value)?,
        };
        if !number.is_finite() {
            return Err(FormulaError::Num);
        }
        let serial = number.floor();
        if !(0.0..=MAX_DATE_SERIAL as f64).contains(&serial) {
            return Err(FormulaError::Num);
        }
        holidays.push(serial as i64);
    }
    let mut sorted = crate::sorting::sort_i64(holidays);
    sorted.dedup();
    Ok(sorted)
}

fn workday(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;
    let current = serial_date_arg(values, 0)?;
    let days = integer_arg(values, 1, None)?;
    let mut holidays = holiday_serials(values, 2)?;
    if days == 0 {
        return Ok(current as f64);
    }
    if days.unsigned_abs() > MAX_DATE_SCAN as u64 {
        return Err(FormulaError::Num);
    }
    // Count whole weeks and holidays instead of visiting every calendar day.
    let mut retained = 0;
    for index in 0..holidays.len() {
        if is_workday(holidays[index])? {
            holidays[retained] = holidays[index];
            retained += 1;
        }
    }
    holidays.truncate(retained);
    let working_days_between = |lower, upper| -> Result<i64, FormulaError> {
        let first = holidays.partition_point(|&serial| serial < lower);
        let last = holidays.partition_point(|&serial| serial <= upper);
        Ok(weekdays_inclusive(lower, upper)? - (last - first) as i64)
    };
    let requested = days.unsigned_abs() as i64;
    let available = if days > 0 {
        working_days_between(current + 1, MAX_DATE_SERIAL)?
    } else {
        working_days_between(0, current - 1)?
    };
    if available < requested {
        return Err(FormulaError::Num);
    }
    let mut lower = if days > 0 { current + 1 } else { 0 };
    let mut upper = if days > 0 {
        MAX_DATE_SERIAL
    } else {
        current - 1
    };
    while lower < upper {
        if days > 0 {
            let middle = lower + div_floor_nonnegative(upper - lower, 2);
            if working_days_between(current + 1, middle)? >= requested {
                upper = middle;
            } else {
                lower = middle + 1;
            }
        } else {
            let middle = lower + div_floor_nonnegative(upper - lower + 1, 2);
            if working_days_between(middle, current - 1)? >= requested {
                lower = middle;
            } else {
                upper = middle - 1;
            }
        }
    }
    Ok(lower as f64)
}

fn cyclic_weekdays(start: i64, end: i64) -> Result<i64, FormulaError> {
    if start > end {
        return Ok(0);
    }
    let length = end - start + 1;
    let mut count = div_floor_nonnegative(length, 7) * 5;
    let mut weekday = sunday_zero_weekday(start)?;
    for _ in 0..rem_floor_nonnegative(length, 7) {
        if !matches!(weekday, 0 | 6) {
            count += 1;
        }
        weekday = rem_floor_nonnegative(weekday + 1, 7);
    }
    Ok(count)
}

fn weekdays_inclusive(start: i64, end: i64) -> Result<i64, FormulaError> {
    if start > end {
        return Ok(0);
    }
    if start <= 60 && end >= 60 {
        let before = cyclic_weekdays(start, 59)?;
        let leap_day = i64::from(is_workday(60)?);
        let after = cyclic_weekdays(61, end)?;
        Ok(before + leap_day + after)
    } else {
        cyclic_weekdays(start, end)
    }
}

fn networkdays(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;
    let start = serial_date_arg(values, 0)?;
    let end = serial_date_arg(values, 1)?;
    let holidays = holiday_serials(values, 2)?;
    let (lower, upper, sign) = if start <= end {
        (start, end, 1i64)
    } else {
        (end, start, -1i64)
    };
    let mut count = weekdays_inclusive(lower, upper)?;
    for holiday in holidays {
        if holiday >= lower && holiday <= upper && is_workday(holiday)? {
            count -= 1;
        }
    }
    Ok((count * sign) as f64)
}

fn interval_has_leap_day(start: i64, end: i64) -> bool {
    let start_year = date_parts(start as f64).map_or(0, |date| date.year);
    let end_year = date_parts(end as f64).map_or(0, |date| date.year);
    (start_year..=end_year).any(|year| {
        is_leap_year(year)
            && exact_date(year, 2, 29)
                .is_some_and(|serial| serial as i64 >= start && (serial as i64) < end)
    })
}

fn actual_actual_yearfrac(start: i64, end: i64) -> Result<f64, FormulaError> {
    if start == end {
        return Ok(0.0);
    }
    let YearMonthDay {
        year: start_year,
        month: start_month,
        day: start_day,
    } = date_parts(start as f64).ok_or(FormulaError::Num)?;
    let YearMonthDay {
        year: end_year,
        month: end_month,
        day: end_day,
    } = date_parts(end as f64).ok_or(FormulaError::Num)?;
    let days = (end - start) as f64;
    if start_year == end_year
        || (end_year == start_year + 1 && (end_month, end_day) <= (start_month, start_day))
    {
        let divisor = if interval_has_leap_day(start, end) {
            366.0
        } else {
            365.0
        };
        return Ok(days / divisor);
    }
    let years = end_year - start_year + 1;
    let mut calendar_days = 0i64;
    for year in start_year..=end_year {
        calendar_days += if is_leap_year(year) { 366 } else { 365 };
    }
    Ok(days / (calendar_days as f64 / years as f64))
}

fn is_last_day_of_february(year: i64, month: i64, day: i64) -> bool {
    month == 2 && day == days_in_month(year, month)
}

fn days_360(start: i64, end: i64, european: bool) -> Result<i64, FormulaError> {
    let YearMonthDay {
        year: start_year,
        month: start_month,
        day: mut start_day,
    } = date_parts(start as f64).ok_or(FormulaError::Num)?;
    let YearMonthDay {
        year: end_year,
        month: end_month,
        day: mut end_day,
    } = date_parts(end as f64).ok_or(FormulaError::Num)?;
    if european {
        start_day = start_day.min(30);
        end_day = end_day.min(30);
    } else {
        let start_last_feb = is_last_day_of_february(start_year, start_month, start_day);
        let end_last_feb = is_last_day_of_february(end_year, end_month, end_day);
        if start_last_feb {
            start_day = 30;
        }
        if start_last_feb && end_last_feb {
            end_day = 30;
        }
        if end_day == 31 && start_day >= 30 {
            end_day = 30;
        }
        if start_day == 31 {
            start_day = 30;
        }
    }
    Ok((end_year - start_year) * 360 + (end_month - start_month) * 30 + end_day - start_day)
}

fn yearfrac(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;
    let start = serial_date_arg(values, 0)?;
    let end = serial_date_arg(values, 1)?;
    let basis = integer_arg(values, 2, Some(0))?;
    if !(0..=4).contains(&basis) {
        return Err(FormulaError::Num);
    }
    let (lower, upper, sign) = if start <= end {
        (start, end, 1.0)
    } else {
        (end, start, -1.0)
    };
    let fraction = match basis {
        0 => days_360(lower, upper, false)? as f64 / 360.0,
        1 => actual_actual_yearfrac(lower, upper)?,
        2 => (upper - lower) as f64 / 360.0,
        3 => (upper - lower) as f64 / 365.0,
        4 => days_360(lower, upper, true)? as f64 / 360.0,
        _ => unreachable!(),
    };
    Ok(fraction * sign)
}

fn time_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 3)?;
    let hour = integer_arg(values, 0, None)?;
    let minute = integer_arg(values, 1, None)?;
    let second = integer_arg(values, 2, None)?;
    if !(0..=MAX_TIME_COMPONENT).contains(&hour)
        || !(0..=MAX_TIME_COMPONENT).contains(&minute)
        || !(0..=MAX_TIME_COMPONENT).contains(&second)
    {
        return Err(FormulaError::Num);
    }
    let total = hour
        .checked_mul(3_600)
        .and_then(|value| {
            minute
                .checked_mul(60)
                .and_then(|minute_seconds| value.checked_add(minute_seconds))
        })
        .and_then(|value| value.checked_add(second))
        .ok_or(FormulaError::Num)?;
    Ok(total.rem_euclid(SECONDS_PER_DAY) as f64 / SECONDS_PER_DAY as f64)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
)]
fn time_component(values: &FuncAccumulator, component: Func) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;
    let serial = temporal_serial(values.arg_value(0).ok_or(FormulaError::Value)?)?;
    let total_seconds = (serial.rem_euclid(1.0) * SECONDS_PER_DAY as f64 + 1e-9).floor() as i64;
    Ok(match component {
        Func::Hour => div_floor_nonnegative(total_seconds, 3_600),
        Func::Minute => div_floor_nonnegative(rem_floor_nonnegative(total_seconds, 3_600), 60),
        Func::Second => rem_floor_nonnegative(total_seconds, 60),
        _ => unreachable!(),
    } as f64)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
)]
pub(super) fn apply(func: Func, values: &FuncAccumulator) -> Option<EvalResult> {
    let result = match func {
        Func::Date => date_function(values),
        Func::DateValue => date_value_function(values),
        Func::Day | Func::Month | Func::Year => require_arity(values, 1, 1).and_then(|_| {
            let serial = number_arg(values, 0, None)?;
            let YearMonthDay { year, month, day } =
                excel_date_parts(serial).ok_or(FormulaError::Num)?;
            Ok(match func {
                Func::Day => day,
                Func::Month => month,
                Func::Year => year,
                _ => unreachable!(),
            } as f64)
        }),
        Func::Time => time_function(values),
        Func::TimeValue => time_value_function(values),
        Func::Hour | Func::Minute | Func::Second => time_component(values, func),
        Func::Days => require_arity(values, 2, 2)
            .and_then(|_| Ok((serial_date_arg(values, 0)? - serial_date_arg(values, 1)?) as f64)),
        Func::EDate | Func::EOMonth => require_arity(values, 2, 2).and_then(|_| {
            add_months(
                serial_date_arg(values, 0)?,
                integer_arg(values, 1, None)?,
                func == Func::EOMonth,
            )
        }),
        Func::Weekday => weekday_function(values),
        Func::WeekNum => week_num_function(values),
        Func::Workday => workday(values),
        Func::NetworkDays => networkdays(values),
        Func::YearFrac => yearfrac(values),
        Func::Days360 => days_360_function(values),
        _ => return None,
    };
    Some(result.map_or_else(Value::Error, Value::number))
}

/// DATE(year, month, day); `#NUM!` for a date before the calendar starts.
fn date_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 3)?;
    let serial = date_serial(
        integer_arg(values, 0, None)?,
        integer_arg(values, 1, None)?,
        integer_arg(values, 2, None)?,
    )?;
    // The calendar starts at serial 0, so a date before it is no date.
    if serial < 0.0 {
        return Err(FormulaError::Num);
    }
    Ok(serial)
}

/// DATEVALUE(text).
fn date_value_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;
    let text = text_arg(values, 0, None)?;
    parse_date_value(&text).ok_or(FormulaError::Value)
}

/// TIMEVALUE(text): the time of day, dropping any date in the text.
fn time_value_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;
    let text = text_arg(values, 0, None)?;
    parse_time_with_date(&text)
        .map(|parsed| parsed.time)
        .ok_or(FormulaError::Value)
}

/// `WEEKDAY(serial, [return_type])`.
fn weekday_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 2)?;
    Ok(weekday_number(
        serial_date_arg(values, 0)?,
        integer_arg(values, 1, Some(1))?,
    )? as f64)
}

/// `WEEKNUM(serial, [return_type])`.
fn week_num_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 2)?;
    Ok(week_number(
        serial_date_arg(values, 0)?,
        integer_arg(values, 1, Some(1))?,
    )? as f64)
}

/// DAYS360(start, end, [european]).
fn days_360_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;
    Ok(days_360(
        serial_date_arg(values, 0)?,
        serial_date_arg(values, 1)?,
        bool_arg(values, 2, Some(false))?,
    )? as f64)
}
