//! The real calendar, in days from 1970-01-01. It has no February 29, 1900: Excel's serial
//! numbers do, and only the engine that reads them adds it.
//!
//! The arithmetic is Howard Hinnant's:
//! <https://howardhinnant.github.io/date_algorithms.html>

#[cfg(test)]
mod tests;

use crate::number::number_conversion::div_floor_nonnegative;

const DAYS_PER_ERA: i64 = 146_097;
const YEARS_PER_ERA: i64 = 400;
/// From 0000-03-01, where the eras begin, to 1970-01-01.
const EPOCH_SHIFT_DAYS: i64 = 719_468;

/// A calendar date. Excel's dates include day 0 of January 1900 and
/// February 29, 1900, which no calendar has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YearMonthDay {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

#[must_use]
pub const fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

#[must_use]
pub const fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[must_use]
pub fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
    year -= i64::from(month <= 2);
    let era = year.div_euclid(YEARS_PER_ERA);
    let year_of_era = year - era * YEARS_PER_ERA;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = div_floor_nonnegative(153 * shifted_month + 2, 5) + day - 1;
    let day_of_era = year_of_era * 365 + div_floor_nonnegative(year_of_era, 4)
        - div_floor_nonnegative(year_of_era, 100)
        + day_of_year;
    era * DAYS_PER_ERA + day_of_era - EPOCH_SHIFT_DAYS
}

#[must_use]
pub fn civil_from_days(days: i64) -> YearMonthDay {
    let shifted = days + EPOCH_SHIFT_DAYS;
    let era = shifted.div_euclid(DAYS_PER_ERA);
    let day_of_era = shifted - era * DAYS_PER_ERA;
    let year_of_era = div_floor_nonnegative(
        day_of_era - div_floor_nonnegative(day_of_era, 1_460)
            + div_floor_nonnegative(day_of_era, 36_524)
            - div_floor_nonnegative(day_of_era, 146_096),
        365,
    );
    let mut year = year_of_era + era * YEARS_PER_ERA;
    let day_of_year = day_of_era
        - (365 * year_of_era + div_floor_nonnegative(year_of_era, 4)
            - div_floor_nonnegative(year_of_era, 100));
    let shifted_month = div_floor_nonnegative(5 * day_of_year + 2, 153);
    let day = day_of_year - div_floor_nonnegative(153 * shifted_month + 2, 5) + 1;
    let month = shifted_month + if shifted_month < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    YearMonthDay { year, month, day }
}
