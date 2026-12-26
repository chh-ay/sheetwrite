//! Dates as text. Excel writes them in files saved as "Strict Open XML".

use crate::workbook::date_system::DateSystem;
use crate::xml::number::parse_index;
use crate::xml::number::parse_number;

const SECONDS_PER_DAY: f64 = 86_400.0;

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
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    let in_calendar = (1..=9999).contains(&year) && (1..=12).contains(&month) && day >= 1;
    if parts.next().is_some() || !in_calendar {
        return None;
    }

    let next_month = if month == 12 {
        day_number(year + 1, 1, 1)
    } else {
        day_number(year, month + 1, 1)
    };

    let first = day_number(year, month, 1);
    if day > next_month - first {
        return None;
    }

    (first + day - 1).checked_sub(day_zero(system))
}

/// Such a file has no 29 February 1900, which other files count.
const fn day_zero(system: DateSystem) -> u32 {
    match system {
        DateSystem::From1900 => day_number(1899, 12, 30),
        DateSystem::From1904 => day_number(1904, 1, 1),
    }
}

/// Days since 1 March of year 0, so that a leap day ends its year.
const fn day_number(year: u32, month: u32, day: u32) -> u32 {
    let (march_year, march_month) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };

    let leap_days =
        march_year.div_euclid(4) - march_year.div_euclid(100) + march_year.div_euclid(400);
    march_year * 365 + leap_days + (153 * march_month + 2).div_euclid(5) + day - 1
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
    let days_before_zero = day_zero(system) - day_zero(DateSystem::From1900);
    let days = total / SECONDS_PER_DAY - f64::from(days_before_zero);
    (days >= 0.0).then_some(days)
}
