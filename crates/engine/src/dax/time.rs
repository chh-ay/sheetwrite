//! Time intelligence: the DAX table functions that turn the dates visible
//! in a context into another set of dates, such as the year to date or the
//! same period a year earlier, after Microsoft's DAX reference and Excel's
//! data model. A date is a whole-day serial, as worksheet dates are. Each
//! function reads the dates of its column visible in the context and the
//! column's every date (its calendar), and returns the calendar dates of
//! the period it names, as a one-column table whose lineage is the column,
//! so `CALCULATE` filters by it.

use std::rc::Rc;

use super::bind::{DatesFunction, Expr, ExprId, Period};
use super::eval::{Evaluator, TableValue};
use super::filter::{CellFilter, Context, RowSet};
use super::model::ColumnId;
use crate::eval::date::{date_parts, date_serial, YearMonthDay};
use crate::types::{FormulaError, Value};

#[cfg(test)]
mod tests;

/// The dates of a period function's column: those visible in the context
/// and the calendar, each sorted and distinct.
struct DateSets {
    visible: Vec<i64>,
    calendar: Vec<i64>,
}

impl<C: CellFilter> Evaluator<'_, '_, C> {
    /// A time-intelligence table function: `ids[0]` is its dates column;
    /// `DATEADD` adds a count and an interval, the year functions an
    /// optional year end such as `"6/30"`.
    pub(crate) fn dates_table(
        &mut self,
        function: DatesFunction,
        ids: &[ExprId],
        context: &Context,
    ) -> Result<Rc<TableValue>, FormulaError> {
        let Some(Expr::Column(column)) = ids.first().map(|id| self.program.expression(*id)) else {
            return Err(FormulaError::Value);
        };
        let sets = self.date_sets(column, context)?;
        let dates = match function {
            DatesFunction::ToDate(period) => {
                let year_end = self.year_end(ids.get(1).copied(), context)?;
                to_date(&sets, period, year_end)
            }
            DatesFunction::SamePeriodLastYear => shifted(&sets, -1, Interval::Months(12))?,
            DatesFunction::DateAdd => {
                let count = self.whole_number(ids.get(1).copied(), context)?;
                let interval = self.whole_number(ids.get(2).copied(), context)?;
                shifted(&sets, count, Interval::of(interval)?)?
            }
            DatesFunction::Previous(period) => {
                let year_end = self.year_end(ids.get(1).copied(), context)?;
                previous(&sets, period, year_end).unwrap_or_default()
            }
            DatesFunction::Next(period) => {
                let year_end = self.year_end(ids.get(1).copied(), context)?;
                next(&sets, period, year_end).unwrap_or_default()
            }
        };
        Ok(Rc::new(TableValue::Tuples {
            columns: Rc::from([Some(column)]),
            values: dates.into_iter().map(serial_value).collect(),
        }))
    }

    /// The dates of `column` visible in `context`, and its calendar.
    fn date_sets(&mut self, column: ColumnId, context: &Context) -> Result<DateSets, FormulaError> {
        let visible_rows = self.visible(column.table, context)?;
        let all_rows = RowSet::all(self.model.table(column.table).rows);
        Ok(DateSets {
            visible: self.column_dates(column, &visible_rows),
            calendar: self.column_dates(column, &all_rows),
        })
    }

    /// The whole-day dates `column` holds in `rows`, sorted and distinct.
    fn column_dates(&self, column: ColumnId, rows: &RowSet) -> Vec<i64> {
        let cells = self.model.column_cells(column);
        let mut dates: Vec<i64> = rows
            .iter()
            .filter_map(|row| match cells.value(row) {
                Value::Number(serial) => whole_day(serial),
                Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => None,
            })
            .collect();
        dates.sort_unstable();
        dates.dedup();
        dates
    }

    /// A whole-number argument, such as `DATEADD`'s count.
    fn whole_number(
        &mut self,
        argument: Option<ExprId>,
        context: &Context,
    ) -> Result<i64, FormulaError> {
        let id = argument.ok_or(FormulaError::Value)?;
        match self.scalar(id, context) {
            Value::Number(number) => crate::convert::excel_integer(number),
            Value::Error(error) => Err(error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
        }
    }

    /// A year end such as `"6/30"`: the month and day a fiscal year ends;
    /// December 31 when left out.
    fn year_end(
        &mut self,
        argument: Option<ExprId>,
        context: &Context,
    ) -> Result<YearEnd, FormulaError> {
        let Some(id) = argument else {
            return Ok(YearEnd::CALENDAR);
        };
        match self.scalar(id, context) {
            Value::Text(text) => YearEnd::parse(&text).ok_or(FormulaError::Value),
            Value::Error(error) => Err(error),
            Value::Number(_) | Value::Bool(_) | Value::Blank => Err(FormulaError::Value),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct YearEnd {
    month: i64,
    day: i64,
}

impl YearEnd {
    const CALENDAR: Self = Self { month: 12, day: 31 };

    /// `"6/30"`, `"6-30"`: month, then day.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().split(['/', '-']);
        let month = parts.next()?.trim().parse().ok()?;
        let day = parts.next()?.trim().parse().ok()?;
        ((1..=12).contains(&month) && (1..=31).contains(&day) && parts.next().is_none())
            .then_some(Self { month, day })
    }
}

/// A `DATEADD` step: days, or months (a quarter is three, a year twelve).
#[derive(Clone, Copy, Debug)]
enum Interval {
    Days,
    Months(i64),
}

impl Interval {
    /// `DATEADD`'s interval as the binder numbers it: the days or months of
    /// one step, 0 for a day.
    const fn of(code: i64) -> Result<Self, FormulaError> {
        match code {
            0 => Ok(Self::Days),
            1 => Ok(Self::Months(1)),
            3 => Ok(Self::Months(3)),
            12 => Ok(Self::Months(12)),
            _ => Err(FormulaError::Value),
        }
    }
}

/// `DATESYTD`, `DATESQTD` and `DATESMTD`: the calendar dates from the start
/// of the period of the last visible date through that date.
fn to_date(sets: &DateSets, period: Period, year_end: YearEnd) -> Vec<i64> {
    let Some(&last) = sets.visible.last() else {
        return Vec::new();
    };
    let Some(start) = period_start(last, period, year_end) else {
        return Vec::new();
    };
    within(&sets.calendar, start, last)
}

/// `PREVIOUSMONTH` and the others: the calendar dates of the period before
/// the one that holds the first visible date.
fn previous(sets: &DateSets, period: Period, year_end: YearEnd) -> Option<Vec<i64>> {
    let last = period_start(*sets.visible.first()?, period, year_end)? - 1;
    let first = period_start(last, period, year_end)?;
    Some(within(&sets.calendar, first, last))
}

/// `NEXTMONTH` and the others: the calendar dates of the period after the
/// one that holds the last visible date.
fn next(sets: &DateSets, period: Period, year_end: YearEnd) -> Option<Vec<i64>> {
    let first = period_end(*sets.visible.last()?, period, year_end)? + 1;
    let last = period_end(first, period, year_end)?;
    Some(within(&sets.calendar, first, last))
}

/// `DATEADD` and `SAMEPERIODLASTYEAR`: each visible date moved by `count`
/// intervals, as Excel's data model moves them. A day past the end of the
/// target month falls on its last day, and a month's last day takes the
/// target month's remaining days with it, so a whole month maps to a whole
/// month. The visible dates must be a run of the calendar.
fn shifted(sets: &DateSets, count: i64, interval: Interval) -> Result<Vec<i64>, FormulaError> {
    if !is_run(&sets.visible, &sets.calendar) {
        return Err(FormulaError::Value);
    }
    let mut moved = Vec::with_capacity(sets.visible.len());
    for &date in &sets.visible {
        match interval {
            Interval::Days => moved.push(date + count),
            Interval::Months(months) => moved_by_months(date, months * count, &mut moved),
        }
    }
    moved.sort_unstable();
    moved.dedup();
    moved.retain(|date| sets.calendar.binary_search(date).is_ok());
    Ok(moved)
}

/// Pushes `date` moved by `months` to `moved`, with the rest of the target
/// month when `date` ends its month.
fn moved_by_months(date: i64, months: i64, moved: &mut Vec<i64>) {
    let Some(parts) = parts_of(date) else {
        return;
    };
    let Some(target_first) = serial_of(parts.year, parts.month + months, 1) else {
        return;
    };
    let Some(target_last) = month_end(target_first) else {
        return;
    };
    let target = (target_first + parts.day - 1).min(target_last);
    let ends_month = month_end(date) == Some(date);
    let last = if ends_month { target_last } else { target };
    moved.extend(target..=last);
}

/// Whether `dates` are consecutive dates of `calendar`.
fn is_run(dates: &[i64], calendar: &[i64]) -> bool {
    let Some(&first) = dates.first() else {
        return true;
    };
    let Ok(start) = calendar.binary_search(&first) else {
        return false;
    };
    calendar
        .get(start..start + dates.len())
        .is_some_and(|run| run == dates)
}

/// The dates of `calendar` from `first` through `last`.
fn within(calendar: &[i64], first: i64, last: i64) -> Vec<i64> {
    let start = calendar.partition_point(|&date| date < first);
    let end = calendar.partition_point(|&date| date <= last);
    calendar
        .get(start..end)
        .map_or_else(Vec::new, <[i64]>::to_vec)
}

fn period_start(date: i64, period: Period, year_end: YearEnd) -> Option<i64> {
    let parts = parts_of(date)?;
    match period {
        Period::Month => serial_of(parts.year, parts.month, 1),
        Period::Quarter => serial_of(parts.year, parts.month - (parts.month - 1).rem_euclid(3), 1),
        Period::Year => {
            // The year starts the day after the last year end before `date`.
            let this_year = year_end_in(parts.year, year_end)?;
            let end = if this_year < date {
                this_year
            } else {
                year_end_in(parts.year - 1, year_end)?
            };
            Some(end + 1)
        }
    }
}

fn period_end(date: i64, period: Period, year_end: YearEnd) -> Option<i64> {
    let parts = parts_of(date)?;
    match period {
        Period::Month => month_end(date),
        Period::Quarter => serial_of(
            parts.year,
            parts.month + (-parts.month).rem_euclid(3) + 1,
            1,
        )
        .map(|next| next - 1),
        Period::Year => {
            let this_year = year_end_in(parts.year, year_end)?;
            if this_year < date {
                year_end_in(parts.year + 1, year_end)
            } else {
                Some(this_year)
            }
        }
    }
}

/// The day a year that ends on `year_end` ends in `year`; a day past the
/// month's end, such as February 29 in a common year, falls on its last day.
fn year_end_in(year: i64, year_end: YearEnd) -> Option<i64> {
    let first = serial_of(year, year_end.month, 1)?;
    let last = month_end(first)?;
    Some((first + year_end.day - 1).min(last))
}

fn month_end(date: i64) -> Option<i64> {
    let parts = parts_of(date)?;
    serial_of(parts.year, parts.month + 1, 1).map(|next| next - 1)
}

fn parts_of(date: i64) -> Option<YearMonthDay> {
    date_parts(crate::convert::f64_from_i64(date))
}

fn serial_of(year: i64, month: i64, day: i64) -> Option<i64> {
    date_serial(year, month, day).ok().and_then(whole_day)
}

/// The whole day of a serial; `None` for a time of day, which no date
/// table row holds.
fn whole_day(serial: f64) -> Option<i64> {
    (serial.fract() == 0.0)
        .then(|| crate::convert::excel_integer(serial).ok())
        .flatten()
}

const fn serial_value(date: i64) -> Value {
    Value::Number(crate::convert::f64_from_i64(date))
}
