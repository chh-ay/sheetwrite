//! The items that a grouping by numbers or parts of dates has, in Excel's order. The first stands
//! for everything before the start, the last for everything after the end. The engine finds a row's
//! group by the same keys (`pivot/grouping.rs` there).

use sheetwrite_base::calendar::civil_from_days;
use sheetwrite_document::{PivotDatePart, PivotItems};

use super::cache::FileRanges;

/// January 1, 1970, as a cell holds it.
const DAY_ZERO_OF_CALENDAR: i64 = 25_569;
const DAYS_OF_MONTHS: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/// The key of a day is its month times this, plus the day.
const DAY_KEY_MONTH: u32 = 100;

/// `None` when they are more than a field can have here.
pub(super) fn keys_of(ranges: &FileRanges) -> Option<Vec<f64>> {
    let mut keys = vec![-f64::MAX];
    match ranges.part {
        None => {
            let count = ((ranges.last - ranges.first) / ranges.width)
                .ceil()
                .max(1.0);
            let starts = numbers_up_to(count)?.map(|index| ranges.first + index * ranges.width);
            keys.extend(starts);
        }
        Some(PivotDatePart::Day) if ranges.width > 1.0 => {
            let count = ((ranges.last.floor() - ranges.first) / ranges.width).floor() + 1.0;
            keys.extend(numbers_up_to(count.max(0.0))?);
        }
        Some(PivotDatePart::Day) => {
            for (month, days) in (1..).zip(DAYS_OF_MONTHS) {
                keys.extend((1..=days).map(|day| f64::from(month * DAY_KEY_MONTH + day)));
            }
        }
        Some(PivotDatePart::Month) => keys.extend((1..=12).map(f64::from)),
        Some(PivotDatePart::Quarter) => keys.extend((1..=4).map(f64::from)),
        Some(PivotDatePart::Year) => {
            let years = year_of(ranges.first)?..=year_of(ranges.last)?;
            keys.extend(years.map(f64::from));
        }
        Some(PivotDatePart::Hour) => keys.extend((0..24).map(f64::from)),
        Some(PivotDatePart::Minute | PivotDatePart::Second) => {
            keys.extend((0..60).map(f64::from));
        }
    }
    keys.push(f64::MAX);
    Some(keys)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a date in a file ends in 9999"
)]
fn year_of(date: f64) -> Option<i32> {
    let day = civil_from_days(date.floor() as i64 - DAY_ZERO_OF_CALENDAR);
    i32::try_from(day.year).ok()
}

fn numbers_up_to(count: f64) -> Option<impl Iterator<Item = f64>> {
    let limit = u32::try_from(PivotItems::COUNT_MAX).ok()?;
    (count <= f64::from(limit)).then(|| {
        (0..limit)
            .map(f64::from)
            .take_while(move |index| *index < count)
    })
}
