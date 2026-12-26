//! Dates as text. Excel writes them in files saved as "Strict Open XML".

use sheetwrite_base::calendar::{days_from_civil, days_in_month};

use crate::date_system::DateSystem;
use crate::number::{parse_index, parse_number};

const SECONDS_PER_DAY: f64 = 86_400.0;
/// From 1899-12-30, which is day 0 after February 1900, to 1970-01-01.
const EPOCH_DATE: i64 = 25_569;

/// The date number of an ISO 8601 date, time or duration, such as `2024-01-02T12:00:00.000`,
/// `06:00:00.000` or `PT36H0M0.000S`.
pub(crate) fn parse_date(text: &str, system: DateSystem) -> Option<f64> {
    if let Some(duration) = text.strip_prefix("PT") {
        return parse_duration(duration, system);
    }

    let (date, time) = match text.split_once('T') {
        Some((before, after)) => (Some(before), Some(after)),
        None if text.contains(':') => (None, Some(text)),
        None => (Some(text), None),
    };

    let days = date.map_or(Some(0), |written| parse_days(written, system))?;
    let fraction = time.map_or(Some(0.0), parse_time)?;
    Some(f64::from(days) + fraction)
}

fn parse_days(date: &str, system: DateSystem) -> Option<u32> {
    let mut parts = date.split('-').map(|part| parse_index(part.as_bytes()));
    let mut next = || Some(i64::from(parts.next()??));
    let (year, month, day) = (next()?, next()?, next()?);
    let is_in_calendar = (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day);
    if parts.next().is_some() || !is_in_calendar {
        return None;
    }

    // Such a file has no 29 February 1900, which other files count.
    let days = u32::try_from(days_from_civil(year, month, day) + EPOCH_DATE).ok()?;
    days.checked_sub(day_zero(system))
}

/// The day from which a workbook counts, as a date of the 1900 system.
const fn day_zero(system: DateSystem) -> u32 {
    match system {
        DateSystem::From1900 => 0,
        DateSystem::From1904 => 1462,
    }
}

fn parse_time(time: &str) -> Option<f64> {
    let mut parts = time.split(':');
    let hours = parse_index(parts.next()?.as_bytes()).filter(|hour| *hour < 24)?;
    let minutes = parse_index(parts.next()?.as_bytes()).filter(|minute| *minute < 60)?;
    let seconds = parse_number(parts.next()?.as_bytes())?;
    if parts.next().is_some() || !(0.0..60.0).contains(&seconds) {
        return None;
    }

    Some((f64::from(hours * 3600 + minutes * 60) + seconds) / SECONDS_PER_DAY)
}

/// Excel counts a duration from the end of 1899, also in a workbook whose dates begin in 1904.
fn parse_duration(duration: &str, system: DateSystem) -> Option<f64> {
    let (hours, after_hours) = duration.split_once('H')?;
    let (minutes, after_minutes) = after_hours.split_once('M')?;
    let seconds = after_minutes.strip_suffix('S')?;

    let whole_minutes = f64::from(parse_index(hours.as_bytes())?) * 60.0
        + f64::from(parse_index(minutes.as_bytes())?);
    let total = whole_minutes * 60.0 + parse_number(seconds.as_bytes())?;
    let days = total / SECONDS_PER_DAY - f64::from(day_zero(system));
    (days >= 0.0).then_some(days)
}
