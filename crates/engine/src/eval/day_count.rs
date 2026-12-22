//! Calendar dates and Excel's five day-count bases, for YEARFRAC, DAYS360
//! and the financial functions.
//!
//! The rules follow Excel's results, which differ from the textbook rules in
//! some places. The 30/360 US rule changes the end date in two ways.

use super::date::{
    calendar_days_in_month, date_serial, days_from_civil, excel_date_parts, is_real_leap_year,
    YearMonthDay,
};
use crate::types::FormulaError;

pub(crate) const MONTHS_PER_YEAR: i64 = 12;
const DAYS_PER_30_360_YEAR: f64 = 360.0;
const DAYS_PER_YEAR: f64 = 365.0;
const DAYS_PER_LEAP_YEAR: f64 = 366.0;
const DAYS_PER_30_360_MONTH: i64 = 30;
const FEBRUARY: i64 = 2;
const LAST_YEAR: i64 = 9_999;

/// Excel's day-count bases, the `basis` argument from 0 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Basis {
    /// 0: 30/360 with the US (NASD) end-of-month rules.
    UsThirty,
    /// 1: actual days over actual days in the year.
    ActualActual,
    /// 2: actual days over 360.
    Actual360,
    /// 3: actual days over 365.
    Actual365,
    /// 4: 30/360 with the European end-of-month rule.
    EuropeanThirty,
}

impl Basis {
    /// Reads a `basis` argument. Excel rounds it down, so -0.1 is outside 0 to
    /// 4 too, which is `#NUM!`.
    pub(crate) fn from_number(value: f64) -> Result<Self, FormulaError> {
        let basis = value.floor();

        if !(0.0..=4.0).contains(&basis) {
            return Err(FormulaError::Num);
        }

        Ok(match basis as u8 {
            0 => Self::UsThirty,
            1 => Self::ActualActual,
            2 => Self::Actual360,
            3 => Self::Actual365,
            _ => Self::EuropeanThirty,
        })
    }

    /// The days from `start` to `end` that count for interest.
    pub(crate) fn days(self, start: Date, end: Date) -> f64 {
        match self {
            Self::UsThirty => days_360_us(start, end, false),
            Self::EuropeanThirty => days_360_european(start, end),
            Self::ActualActual | Self::Actual360 | Self::Actual365 => actual_days(start, end),
        }
    }

    /// The days in a year for an interval from `start` to `end`.
    pub(crate) fn year_days(self, start: Date, end: Date) -> f64 {
        match self {
            Self::Actual365 => DAYS_PER_YEAR,
            Self::ActualActual => actual_year_days(start, end),
            Self::UsThirty | Self::Actual360 | Self::EuropeanThirty => DAYS_PER_30_360_YEAR,
        }
    }

    /// The days in a regular coupon period from `previous` to `next`. The
    /// actual basis counts real days, without serial 60's February 29, 1900:
    /// the coupon period from November 15, 1899 to May 15, 1900 has 181
    /// (verified in Excel 16.0.20625).
    pub(crate) fn period_days(self, previous: Date, next: Date, frequency: f64) -> f64 {
        match self {
            Self::ActualActual => real_days(previous, next),
            Self::Actual365 => DAYS_PER_YEAR / frequency,
            Self::UsThirty | Self::Actual360 | Self::EuropeanThirty => {
                DAYS_PER_30_360_YEAR / frequency
            }
        }
    }
}

/// A calendar date. Fields are in year, month, day order, so the derived
/// order is the date order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Date {
    year: i64,
    month: i64,
    day: i64,
}

impl Date {
    /// Serial 0, which Excel shows as 1900-01-00: the earliest date a
    /// security function reads, and where a coupon date before 1900 stops.
    pub(crate) const DAY_ZERO: Self = Self {
        year: 1900,
        month: 1,
        day: 0,
    };
    const FIRST_OF_1900: Self = Self {
        year: 1900,
        month: 1,
        day: 1,
    };

    /// Reads a date serial and drops the time of day. Serial 0 is 1900-01-00.
    /// Any other number outside Excel's dates is `#NUM!` (verified in Excel
    /// 16.0.20625).
    #[inline(never)]
    pub(crate) fn from_serial(serial: f64) -> Result<Self, FormulaError> {
        let YearMonthDay { year, month, day } =
            excel_date_parts(serial.floor()).ok_or(FormulaError::Num)?;

        Ok(Self { year, month, day })
    }

    /// The date serial, or NaN for a date after the last Excel date. A date
    /// before 1900 counts real days back from 1900-01-01, serial 1.
    #[inline(never)]
    pub(crate) fn serial(self) -> f64 {
        if self < Self::FIRST_OF_1900 {
            return 1.0 - real_days(self, Self::FIRST_OF_1900);
        }
        date_serial(self.year, self.month, self.day).unwrap_or(f64::NAN)
    }

    /// The days since an arbitrary fixed day in the real calendar, which has
    /// no February 29, 1900.
    fn calendar_day(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// The calendar months from `self` to `later`, whatever their days.
    pub(crate) const fn months_until(self, later: Self) -> i64 {
        (later.year - self.year) * MONTHS_PER_YEAR + later.month - self.month
    }

    pub(crate) const fn month(self) -> i64 {
        self.month
    }

    pub(crate) const fn day(self) -> i64 {
        self.day
    }

    pub(crate) const fn is_last_day_of_month(self) -> bool {
        self.day == calendar_days_in_month(self.year, self.month)
    }

    pub(crate) const fn is_after_excel_dates(self) -> bool {
        self.year > LAST_YEAR
    }

    pub(crate) const fn is_leap_year(self) -> bool {
        is_real_leap_year(self.year)
    }

    const fn is_last_day_of_february(self) -> bool {
        self.month == FEBRUARY && self.is_last_day_of_month()
    }

    /// Moves the date by whole months. The day stays the same unless the
    /// new month is shorter; `to_last_day` moves it to the month's last day.
    pub(crate) fn add_months(self, months: i64, to_last_day: bool) -> Self {
        let total = self.year * MONTHS_PER_YEAR + self.month - 1 + months;
        let year = total.div_euclid(MONTHS_PER_YEAR);
        let month = total.rem_euclid(MONTHS_PER_YEAR) + 1;
        let last_day = calendar_days_in_month(year, month);

        let day = if to_last_day {
            last_day
        } else {
            self.day.min(last_day)
        };

        Self { year, month, day }
    }

    pub(crate) const fn with_day(self, day: i64) -> Self {
        Self { day, ..self }
    }

    pub(crate) const fn month_end(self) -> Self {
        self.with_day(calendar_days_in_month(self.year, self.month))
    }
}

pub(crate) fn actual_days(start: Date, end: Date) -> f64 {
    end.serial() - start.serial()
}

/// The days from `start` to `end` in the real calendar.
fn real_days(start: Date, end: Date) -> f64 {
    (end.calendar_day() - start.calendar_day()) as f64
}

/// US 30/360 days. A start date on the 31st or on the last day of February
/// counts as the 30th. An end date on the last day of February counts as the
/// 30th when the start date is one too, and an end date on the 31st when the
/// start day is 30 or 31. `change_both` changes such end dates whatever the
/// start date. `#[inline(never)]`: its callers in this family inlined it four
/// times, which added 4 KB to the family.
#[inline(never)]
pub(crate) const fn days_360_us(start: Date, end: Date, change_both: bool) -> f64 {
    let mut start_day = start.day;
    let mut end_day =
        if end.is_last_day_of_february() && (start.is_last_day_of_february() || change_both) {
            DAYS_PER_30_360_MONTH
        } else {
            end.day
        };

    if end_day == 31 && (start_day >= DAYS_PER_30_360_MONTH || change_both) {
        end_day = DAYS_PER_30_360_MONTH;
    }

    if start_day == 31 || start.is_last_day_of_february() {
        start_day = DAYS_PER_30_360_MONTH;
    }

    days_360(start, start_day, end, end_day)
}

/// DAYS360's US rule. It differs from the `basis` argument's: a start on the
/// last day of February, the 29th in 1900, counts as the 30th before the end
/// date is looked at, and an end in February keeps its day (verified in Excel
/// 16.0.20625).
pub(crate) fn days_360_worksheet(start: Date, end: Date) -> f64 {
    let is_february_end = if start.year == Date::DAY_ZERO.year {
        start.month == FEBRUARY && start.day == 29
    } else {
        start.is_last_day_of_february()
    };

    let start_day = if is_february_end {
        DAYS_PER_30_360_MONTH
    } else {
        start.day.min(DAYS_PER_30_360_MONTH)
    };

    let end_day = if start_day == DAYS_PER_30_360_MONTH {
        end.day.min(DAYS_PER_30_360_MONTH)
    } else {
        end.day
    };

    days_360(start, start_day, end, end_day)
}

/// European 30/360 days: a 31st counts as the 30th.
fn days_360_european(start: Date, end: Date) -> f64 {
    days_360(
        start,
        start.day.min(DAYS_PER_30_360_MONTH),
        end,
        end.day.min(DAYS_PER_30_360_MONTH),
    )
}

const fn days_360(start: Date, start_day: i64, end: Date, end_day: i64) -> f64 {
    let years = end.year - start.year;
    let months = end.month - start.month;

    (years * 360 + months * DAYS_PER_30_360_MONTH + end_day - start_day) as f64
}

/// The actual/actual year length. An interval inside one calendar year has
/// 366 days when that year is a leap year. An interval of up to one year
/// across two calendar years has 366 days when it holds a 29 February or
/// ends on one. A longer interval uses the average length of the calendar
/// years it touches.
fn actual_year_days(start: Date, end: Date) -> f64 {
    let is_within_a_year = start.year == end.year
        || (end.year == start.year + 1 && (start.month, start.day) >= (end.month, end.day));

    if !is_within_a_year {
        let years = end.year - start.year + 1;
        let first = Date {
            year: start.year,
            month: 1,
            day: 1,
        };
        let after_last = Date {
            year: end.year + 1,
            month: 1,
            day: 1,
        };

        // Real days, so 1900 has 365 (verified in Excel 16.0.20625).
        return real_days(first, after_last) / years as f64;
    }

    if holds_leap_day(start, end) {
        DAYS_PER_LEAP_YEAR
    } else {
        DAYS_PER_YEAR
    }
}

const fn holds_leap_day(start: Date, end: Date) -> bool {
    if start.year == end.year {
        return start.is_leap_year();
    }

    if end.month == FEBRUARY && end.day == 29 {
        return true;
    }

    if start.is_leap_year() {
        start.month <= FEBRUARY
    } else {
        end.is_leap_year() && end.month > FEBRUARY
    }
}
