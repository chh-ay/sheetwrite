use std::cell::Cell;
use std::ops::Range;

use crate::convert::{div_floor_nonnegative, excel_integer, f64_from_i64, rem_floor_nonnegative};
use crate::formula::Func;
use crate::host::clock::local_milliseconds;
use crate::host::families::is_resident;
use crate::host::families::Module;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::Value;

use super::almost_whole::{almost_whole, position_arg};
use super::day_count::{days_360_worksheet, Basis, Date};
use super::functions::{
    bool_arg, integer_arg, number_arg, require_arity, text_arg, FuncAccumulator,
};
use super::value::{number_from_text, number_from_value, read_date_time};
use crate::number_text::number_format::significant;
use crate::number_text::number_format::whole_text;
use crate::number_text::number_locale::NumberLocale;
use crate::number_text::number_locale::Shown;
use sheetwrite_base::calendar::civil_from_days;
use sheetwrite_base::calendar::days_from_civil;
use sheetwrite_base::calendar::days_in_month;
use sheetwrite_base::calendar::YearMonthDay;
use sheetwrite_base::format_code::meridiem_len;
use sheetwrite_base::format_code::DatePart;
use sheetwrite_base::format_code::DateParts;
use sheetwrite_base::format_code::DateUnit;
use sheetwrite_base::format_code::SECONDS_PER_HOUR;
use sheetwrite_base::format_code::SECONDS_PER_MINUTE;

const UNIX_EPOCH_SERIAL: i64 = 25_569;
const SECONDS_PER_DAY: i64 = 86_400;
const MIN_SUPPORTED_SERIAL: i64 = -693_960;
const MAX_DATE_SERIAL: i64 = 2_958_465;
const MAX_DATE_SCAN: usize = MAX_DATE_SERIAL as usize + 1;
const MAX_DATE_TIME_PART: i64 = 32_767;
const MILLISECONDS_PER_DAY: f64 = (SECONDS_PER_DAY * 1_000) as f64;

/// What the user's wall clock shows, as a serial.
pub(super) fn host_clock_serial() -> f64 {
    // Whole milliseconds, so only the division rounds.
    (local_milliseconds() + UNIX_EPOCH_SERIAL as f64 * MILLISECONDS_PER_DAY) / MILLISECONDS_PER_DAY
}

/// The time that TODAY and NOW give everywhere. The first one that asks after [`Self::forget`]
/// reads the clock, and the others get the same moment. An edit that nobody asks for the time never
/// leaves the engine for it.
#[derive(Clone, Debug, Default)]
pub(crate) struct SharedTime(Cell<Option<f64>>);

impl SharedTime {
    pub(crate) const fn at(serial: f64) -> Self {
        Self(Cell::new(Some(serial)))
    }

    pub(crate) fn serial(&self) -> f64 {
        self.0.get().unwrap_or_else(|| {
            let serial = host_clock_serial();
            self.0.set(Some(serial));
            serial
        })
    }

    pub(crate) fn forget(&mut self) {
        *self = Self::default();
    }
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

/// Excel's calendar starts at serial 0, shown as 1900-01-00, and a negative serial is not a date.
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

/// Returns `None` when the date does not exist (February 30) or lies outside Excel's years.
pub(super) fn exact_date(year: i64, month: i64, day: i64) -> Option<f64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let serial = date_serial(year, month, day).ok()?;
    (date_parts(serial) == Some(YearMonthDay { year, month, day })).then_some(serial)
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
    day_of(date_number_arg(values, index)?)
}

fn shown_date_arg(values: &FuncAccumulator, index: usize) -> Result<i64, FormulaError> {
    day_of(to_nearest_second(date_number_arg(values, index)?))
}

/// DAY, MONTH, YEAR, WEEKDAY and DAYS360 round the time to a whole second, so
/// half a second before midnight is the next day. YEARFRAC, WEEKNUM and the
/// coupon functions don't. A negative number stays one, which is no date
/// (verified in Excel 16.0.20625).
fn to_nearest_second(serial: f64) -> f64 {
    if serial < 0.0 {
        return serial;
    }

    serial + 0.5 / SECONDS_PER_DAY as f64
}

fn day_of(serial: f64) -> Result<i64, FormulaError> {
    let day = serial.floor();

    if !(0.0..=MAX_DATE_SERIAL as f64).contains(&day) {
        return Err(FormulaError::Num);
    }

    Ok(day as i64)
}

fn date_number_arg(values: &FuncAccumulator, index: usize) -> Result<f64, FormulaError> {
    let value = values.arg_value(index).ok_or(FormulaError::Value)?;

    let number = match value {
        Value::Text(text) => number_from_text(text)?,
        Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
            number_from_value(value)?
        }
    };

    if number.is_finite() {
        Ok(number)
    } else {
        Err(FormulaError::Num)
    }
}

/// Writes at most [`MAX_PADDED_DIGITS`] digits, and writes them itself: the formatting machinery
/// would add to the engine's size.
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
const MAX_PADDED_DIGITS: usize = 24;
/// From here on a count of seconds has more digits than Excel keeps.
const EXACT_UNITS: f64 = 1e15;
const SHORT_CODE_LEN: usize = 32;
/// Room for names longer than their codes, so the result rarely grows.
const SHOWN_EXTRA_LEN: usize = 16;
/// The Buddhist calendar counts from 543 years earlier.
const BUDDHIST_YEARS: i64 = 543;

/// What a date section has beside its plain codes.
#[derive(Default)]
struct CodeMarks {
    /// Where the hour with `AM/PM` starts: the last one, and any before it are of 24 hours.
    twelve_hour_at: Option<usize>,
    /// The most decimals of a second that the section shows.
    fraction_digits: usize,
    /// The seconds in the unit that counts on past its limit, in a section with a bracket such as
    /// `[m]`. It's the largest unit there, wherever it stands: `[h] h` with 1.5 is `36 36`, and
    /// `[m] h` counts the hours.
    counted: Option<u64>,
    /// Minutes or seconds before a bracket with the same unit, as in `ss [s]`, which Excel can't
    /// show.
    is_refused: bool,
}

impl CodeMarks {
    /// One scan finds the bytes that most codes don't have.
    fn of(code: &[u8]) -> Self {
        let (mut has_meridiem, mut has_point, mut has_bracket) = (false, false, false);
        for (at, byte) in code.iter().enumerate() {
            match byte {
                b'a' => has_meridiem |= meridiem_len(&code[at..]) > 0,
                b'.' => has_point = true,
                b'[' => has_bracket = true,
                _ => {}
            }
        }

        let mut marks = Self::default();
        if has_meridiem {
            let hours = DateParts::of(code).filter(|part| part.unit == DateUnit::Hour);
            marks.twelve_hour_at = hours.last().map(|part| part.letters.start);
        }
        if has_point {
            let digits = DateParts::of(code)
                .filter(|part| part.unit == DateUnit::SecondFraction)
                .map(|part| second_digits(&part.letters));
            marks.fraction_digits = digits.max().unwrap_or(0);
        }
        if has_bracket {
            marks.count_units(code);
        }
        marks
    }

    fn count_units(&mut self, code: &[u8]) {
        let mut largest = 0;
        for DatePart { unit, letters } in DateParts::of(code) {
            let Some(seconds) = unit.seconds() else {
                continue;
            };

            if matches!(unit, DateUnit::Elapsed(_)) {
                self.is_refused |= seconds < SECONDS_PER_HOUR
                    && DateParts::of(&code[..letters.start - 1])
                        .any(|before| before.unit.seconds() == Some(seconds));
                self.counted = Some(largest);
            }
            // Before the bracket, `m` and `mm` don't count.
            if self.counted.is_some() || unit != DateUnit::Minute {
                largest = largest.max(seconds);
            }
        }

        self.counted = self.counted.map(|_| largest);
    }
}

/// The decimals that `.00` shows.
fn second_digits(letters: &Range<usize>) -> usize {
    (letters.len() - 1).min(MAX_SECOND_DIGITS)
}

/// What Excel shows for a counted unit behind another code: 12 hours and a day for each second of
/// the time, so `d [h]` with 45000.123, at 02:57:07.2, is `15 184`. With decimals of a second in the
/// section, it takes those digits instead. `units` is the time in seconds or their decimals, and
/// `shown` the same rounded.
fn late_count(unit: u64, units: f64, shown: u64, fraction_scale: u64) -> u64 {
    const EXACT_DECIMALS: f64 = 1e6;
    let limit = if fraction_scale == 1 {
        SECONDS_PER_MINUTE
    } else {
        fraction_scale
    };
    let rest = ((units - shown as f64) * EXACT_DECIMALS).round() / EXACT_DECIMALS;
    let hours = 12.0 + 24.0 * ((shown % limit) as f64 + rest);
    significant(hours * SECONDS_PER_HOUR.div_euclid(unit) as f64) as u64
}

/// The name that a run of 3 or more letters shows: `mmm`, `mmmm`, `mmmmm`, `ddd` or `dddd`.
fn date_name(is_month: bool, run: usize, names: &NumberLocale, month: i64, days: u64) -> &str {
    let month_index = month as usize - 1;
    // Serial 1 was a Sunday in Excel's count.
    let weekday = ((days + 6) % 7) as usize;
    match (is_month, run) {
        (true, 3) => names.month_abbreviations.get(month_index),
        (true, 5) => {
            let month_name = names.month_names.get(month_index);
            let first_letter = month_name.chars().next().map_or(0, char::len_utf8);
            &month_name[..first_letter]
        }
        (true, _) => names.month_names.get(month_index),
        (false, 3) => names.day_abbreviations.get(weekday),
        (false, _) => names.day_names.get(weekday),
    }
}

const LAST_DAY: u64 = MAX_DATE_SERIAL as u64;

/// Writes into `short` when the text fits, so that the usual code needs no allocation. Lowercase
/// only changes ASCII letters, so its byte positions are the section's.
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

/// Returns `Ok(None)` when the section has no date or time code. A negative serial, or one that
/// rounds past 31 December 9999, is `#VALUE!`, whose cell Excel fills with `#`. `is_negative` tells
/// that the number itself has a sign; elapsed times such as `[h]` take it.
pub(super) fn format_date_serial(
    serial: f64,
    is_negative: bool,
    section: &str,
    locale: Shown<'_>,
) -> Result<Option<String>, FormulaError> {
    match date_text(serial, is_negative, section, locale) {
        None => Ok(None),
        Some((_, false)) => Err(FormulaError::Value),
        Some((text, true)) => Ok(Some(text)),
    }
}

/// `AM` or `PM` in capitals however `am/pm` is written, and `A/P` as the code spells each letter
/// (verified in Excel 16.0.20625).
const fn meridiem(written: &[u8], is_before_noon: bool) -> &[u8] {
    match (written, is_before_noon) {
        ([before, b'/', _], true) => std::slice::from_ref(before),
        ([_, b'/', after], false) => std::slice::from_ref(after),
        (_, true) => b"AM",
        (_, false) => b"PM",
    }
}

/// `None` when the section has no date or time code; the flag is whether Excel can
/// show the serial. `[h]` alone counts from zero, so it has a sign and no last day.
fn date_text(
    serial: f64,
    is_negative: bool,
    section: &str,
    locale: Shown<'_>,
) -> Option<(String, bool)> {
    let written_serial = serial.abs();
    let mut short = [0u8; SHORT_CODE_LEN];
    let mut long = Vec::new();
    let code = lowercase(section, &mut short, &mut long);
    let CodeMarks {
        twelve_hour_at,
        fraction_digits,
        counted,
        is_refused,
    } = CodeMarks::of(code);
    if is_refused {
        return Some((String::new(), false));
    }

    let fraction_scale = 10u64.pow(fraction_digits as u32);
    let exact_units = written_serial * SECONDS_PER_DAY as f64 * fraction_scale as f64;
    let units = exact_units.round() as u64;
    let mut follows_other_code = false;
    let seconds = units.div_euclid(fraction_scale);
    let days = seconds.div_euclid(SECONDS_PER_DAY as u64);
    let in_range = !is_negative && days <= LAST_DAY;
    let YearMonthDay { year, month, day } = excel_date_parts(days.min(LAST_DAY) as f64)?;
    let day_seconds = seconds % SECONDS_PER_DAY as u64;
    let hour = day_seconds.div_euclid(SECONDS_PER_HOUR);
    let names = locale.names_for(section);

    let mut shown = Vec::with_capacity(code.len() + SHOWN_EXTRA_LEN);
    let mut has_code = false;
    let mut has_date_code = fraction_digits > 0;
    for DatePart { unit, letters } in DateParts::of(code) {
        let run = letters.len();
        let mut text: &[u8] = b"";
        let mut number = match &unit {
            DateUnit::Year { digits: 2 } => Some((year as u64 % 100, 2)),
            DateUnit::Year { digits } => Some((year as u64, *digits)),
            DateUnit::BuddhistYear { digits: 2 } => Some(((year + BUDDHIST_YEARS) as u64 % 100, 2)),
            DateUnit::BuddhistYear { digits } => Some(((year + BUDDHIST_YEARS) as u64, *digits)),
            DateUnit::Month if run <= 2 => Some((month as u64, run)),
            DateUnit::Day if run <= 2 => Some((day as u64, run)),
            DateUnit::Month | DateUnit::Day | DateUnit::Weekday => {
                text = date_name(unit == DateUnit::Month, run, names, month, days).as_bytes();
                None
            }
            DateUnit::Hour => {
                let shown_hour = if twelve_hour_at == Some(letters.start) {
                    (hour + 11) % 12 + 1
                } else {
                    hour
                };
                Some((shown_hour, run.min(2)))
            }
            DateUnit::Minute => Some((day_seconds.div_euclid(SECONDS_PER_MINUTE) % 60, run)),
            DateUnit::Second => Some((day_seconds % SECONDS_PER_MINUTE, run.min(2))),
            DateUnit::SecondFraction => {
                text = locale.decimal().as_bytes();
                let digits = second_digits(&letters);
                let dropped = 10u64.pow((fraction_digits - digits) as u32);
                Some(((units % fraction_scale).div_euclid(dropped), digits))
            }
            // A smaller unit than the largest shows the clock.
            DateUnit::Elapsed(seconds_in_unit) => {
                let limit = if *seconds_in_unit == SECONDS_PER_HOUR {
                    24
                } else {
                    60
                };
                Some((seconds.div_euclid(*seconds_in_unit) % limit, run))
            }
            DateUnit::Meridiem => {
                text = meridiem(&section.as_bytes()[letters], hour < 12);
                None
            }
            DateUnit::Separator => {
                text = locale.date_separator().as_bytes();
                None
            }
            DateUnit::Gap => {
                text = b" ";
                None
            }
            DateUnit::Text(written) => {
                text = &section.as_bytes()[written.clone()];
                None
            }
            DateUnit::Era => None,
            DateUnit::Unreadable => return None,
        };
        let counted_here = unit.seconds().filter(|&seconds| counted == Some(seconds));
        let counts_on = counted_here.is_some();
        if let (Some((value, _)), Some(time_unit)) = (&mut number, counted_here) {
            if follows_other_code {
                let exact = significant(exact_units);
                *value = late_count(time_unit, exact, units, fraction_scale);
            } else if exact_units < EXACT_UNITS {
                *value = seconds.div_euclid(time_unit);
            } else {
                let per_day = (SECONDS_PER_DAY as u64).div_euclid(time_unit);
                shown.extend_from_slice(whole_text(written_serial * per_day as f64).as_bytes());
                number = None;
            }
        }
        shown.extend_from_slice(text);
        if let Some((value, width)) = number {
            push_padded(&mut shown, value, width);
        }
        if unit.is_code() {
            has_code = true;
            // A count from zero has a sign and no last day.
            has_date_code |= !counts_on || follows_other_code;
            follows_other_code |= !counts_on;
        } else {
            follows_other_code |= unit == DateUnit::SecondFraction;
        }
    }
    let text = String::from_utf8(shown).ok()?;
    if !has_code {
        return None;
    }

    Some(if has_date_code {
        (text, in_range)
    } else if serial < 0.0 {
        (format!("-{text}"), true)
    } else {
        (text, true)
    })
}

/// EDATE and EOMONTH. Serial 0 is 1900-01-00, so `EOMONTH(0,0)` is 31 and
/// `EDATE(0,1)` is day 0 of February, January 31.
/// They count months in the real calendar, though serial 60 shows as February 29,
/// 1900: `EOMONTH(1,1)` and `EDATE(60,0)` are 59 (verified in Excel 16.0.20625).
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
    let month_days = days_in_month(target_year, target_month);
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
            Value::Number(number) => *number,
            Value::Text(text) => number_from_text(text)?,
            Value::Bool(_) => return Err(FormulaError::Value),
            Value::Error(error) => return Err(*error),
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
    let mut sorted = crate::value::sorting::sort_i64(holidays);
    sorted.dedup();
    Ok(sorted)
}

/// The days that WORKDAY and WORKDAY.INTL move. Unlike the months of EDATE they
/// round down, so -0.5 is one workday back.
pub(super) fn workdays_arg(values: &FuncAccumulator) -> Result<i64, FormulaError> {
    let days = number_arg(values, 1, None)?.floor();
    if days.abs() > MAX_DATE_SCAN as f64 {
        return Err(FormulaError::Num);
    }

    Ok(days as i64)
}

fn workday(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;
    let current = serial_date_arg(values, 0)?;
    let days = workdays_arg(values)?;
    // Excel checks no holiday then: `=WORKDAY(45000,0,"x")` is 45000.
    if days == 0 {
        return Ok(current as f64);
    }

    let mut holidays = holiday_serials(values, 2)?;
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

/// `YEARFRAC(start, end, [basis])`: a share of a year, whatever the order of
/// the dates.
fn yearfrac(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;

    // Excel reads the basis before the dates.
    let basis = Basis::from_number(number_arg(values, 2, Some(0.0))?)?;
    let start = Date::from_serial(serial_date_arg(values, 0)? as f64)?;
    let end = Date::from_serial(serial_date_arg(values, 1)? as f64)?;
    let (first, last) = (start.min(end), start.max(end));

    Ok(basis.days(first, last) / basis.year_days(first, last))
}

/// A part of DATE or TIME: a minute of -2.5 is -3.
#[inline(never)]
fn date_time_part(values: &FuncAccumulator, index: usize) -> Result<f64, FormulaError> {
    number_arg(values, index, None).map(almost_whole)
}

fn time_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 3)?;
    let hour = date_time_part(values, 0)?;
    let minute = date_time_part(values, 1)?;
    let second = date_time_part(values, 2)?;
    let limit = f64_from_i64(MAX_DATE_TIME_PART);
    let total = hour * 3_600.0 + minute * 60.0 + second;
    // One part can be negative as long as the time is not.
    if hour.max(minute).max(second) > limit || total < 0.0 {
        return Err(FormulaError::Num);
    }
    // In integers: a remainder of floats adds 2 KB to the engine.
    let seconds = excel_integer(total)?;
    Ok(rem_floor_nonnegative(seconds, SECONDS_PER_DAY) as f64 / SECONDS_PER_DAY as f64)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
)]
fn time_component(values: &FuncAccumulator, component: Func) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;
    let serial = temporal_serial(values.arg_value(0).ok_or(FormulaError::Value)?)?;
    if serial >= f64_from_i64(MAX_DATE_SERIAL + 1) {
        return Err(FormulaError::Num);
    }
    // To the nearest second; one that rounds up to 24:00 is 0:00.
    let seconds = (serial.rem_euclid(1.0) * SECONDS_PER_DAY as f64).round() as i64;
    let total_seconds = rem_floor_nonnegative(seconds, SECONDS_PER_DAY);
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
            let serial = to_nearest_second(number_arg(values, 0, None)?);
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
        Func::WeekNum | Func::Workday | Func::NetworkDays | Func::YearFrac | Func::Days360 => {
            if !is_resident(Module::Dates) {
                return Some(Value::Error(FormulaError::Loading));
            }
            rare_dates_family(func, values)
        }
        _ => return None,
    };
    Some(result.map_or_else(Value::Error, Value::number))
}

/// The month or day of DATE. One outside 16 bits reads as the largest one,
/// also below zero.
#[inline(never)]
fn day_or_month(values: &FuncAccumulator, index: usize) -> Result<i64, FormulaError> {
    let limit = f64_from_i64(MAX_DATE_TIME_PART);
    let number = date_time_part(values, index)?;
    Ok(if (-limit - 1.0..=limit).contains(&number) {
        number as i64
    } else {
        MAX_DATE_TIME_PART
    })
}

/// DATE(year, month, day); `#NUM!` for a date before the calendar starts.
fn date_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 3)?;
    let year = position_arg(values, 0, None)?;
    let month = day_or_month(values, 1)?;
    let day = day_or_month(values, 2)?;
    if month == MAX_DATE_TIME_PART {
        return Err(FormulaError::Num);
    }
    let serial = date_serial(year, month, day)?;
    // The calendar starts at serial 0, so a date before it is no date.
    if serial < 0.0 {
        return Err(FormulaError::Num);
    }
    Ok(serial)
}

/// A time past 24 hours moves the date on: `1/31/2024 25:00` is February 1.
fn date_value_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;
    let text = text_arg(values, 0, None)?;
    read_date_time(&text)
        .map(f64::floor)
        .ok_or(FormulaError::Value)
}

/// Excel subtracts the day from the serial, so its result carries the serial's rounding
/// (`2024-06-01 14:00` is 0.5833333333357587).
fn time_value_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 1)?;
    let text = text_arg(values, 0, None)?;
    read_date_time(&text)
        .map(|serial| serial - serial.floor())
        .ok_or(FormulaError::Value)
}

fn weekday_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 2)?;
    Ok(weekday_number(
        shown_date_arg(values, 0)?,
        position_arg(values, 1, Some(1))?,
    )? as f64)
}

fn week_num_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 1, 2)?;
    Ok(week_number(
        serial_date_arg(values, 0)?,
        position_arg(values, 1, Some(1))?,
    )? as f64)
}

fn days_360_function(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 2, 3)?;

    let start = Date::from_serial(shown_date_arg(values, 0)? as f64)?;
    let end = Date::from_serial(shown_date_arg(values, 1)? as f64)?;

    Ok(if bool_arg(values, 2, Some(false))? {
        Basis::EuropeanThirty.days(start, end)
    } else {
        days_360_worksheet(start, end)
    })
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "`apply` sends only the functions listed here"
)]
#[inline(never)]
fn rare_dates_family(func: Func, values: &FuncAccumulator) -> Result<f64, FormulaError> {
    match func {
        Func::WeekNum => week_num_function(values),
        Func::Workday => workday(values),
        Func::NetworkDays => networkdays(values),
        Func::YearFrac => yearfrac(values),
        Func::Days360 => days_360_function(values),
        _ => Err(FormulaError::Value),
    }
}
