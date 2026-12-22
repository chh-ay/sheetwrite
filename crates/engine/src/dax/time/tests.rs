use super::*;

fn day(year: i64, month: i64, day: i64) -> i64 {
    serial_of(year, month, day).expect("a valid date")
}

/// Every day of 2023 through 2026, with `first` through `last` visible.
fn dates_showing(first: i64, last: i64) -> DateSets {
    DateSets {
        visible: (first..=last).collect(),
        calendar: (day(2023, 1, 1)..=day(2026, 12, 31)).collect(),
    }
}

/// A first day, a last day and the count of days.
type Span = (i64, i64, usize);

/// The span of `dates`; `None` for none.
fn span(dates: Option<Vec<i64>>) -> Option<Span> {
    dates.and_then(|days| Some((*days.first()?, *days.last()?, days.len())))
}

/// Excel's results for a year end inside a month.
#[test]
fn neighbouring_years_end_on_the_year_end() {
    let in_2025 = dates_showing(day(2025, 1, 1), day(2025, 12, 31));
    let in_2026 = dates_showing(day(2026, 1, 1), day(2026, 12, 31));
    let in_march = dates_showing(day(2026, 3, 1), day(2026, 3, 31));
    let july_20 = YearEnd { month: 7, day: 20 };
    let february_28 = YearEnd { month: 2, day: 28 };

    let before = |sets, year_end| span(previous(sets, Period::Year, year_end));
    let to_july = Some((day(2024, 7, 21), day(2025, 7, 20), 365));
    assert_eq!(before(&in_2026, july_20), to_july);
    assert_eq!(before(&in_march, july_20), to_july);
    assert_eq!(
        before(&in_2025, july_20),
        Some((day(2023, 7, 21), day(2024, 7, 20), 366))
    );
    assert_eq!(
        before(&in_2026, february_28),
        Some((day(2024, 2, 29), day(2025, 2, 28), 366))
    );
    assert_eq!(
        before(&in_2025, february_28),
        Some((day(2023, 3, 1), day(2024, 2, 28), 365))
    );
    assert_eq!(
        before(&in_march, february_28),
        Some((day(2025, 3, 1), day(2026, 2, 28), 365))
    );

    let after = |sets, year_end| span(next(sets, Period::Year, year_end));
    let from_july = Some((day(2026, 7, 21), day(2026, 12, 31), 164));
    assert_eq!(after(&in_2025, july_20), from_july);
    assert_eq!(after(&in_march, july_20), from_july);
    assert_eq!(after(&in_2026, july_20), None);
    assert_eq!(
        after(&in_2025, february_28),
        Some((day(2026, 3, 1), day(2026, 12, 31), 306))
    );
    assert_eq!(after(&in_march, february_28), None);
}

#[test]
fn neighbouring_quarters_and_months_are_whole() {
    let in_may = dates_showing(day(2025, 5, 10), day(2025, 5, 12));
    let year_end = YearEnd::CALENDAR;
    assert_eq!(
        span(previous(&in_may, Period::Quarter, year_end)),
        Some((day(2025, 1, 1), day(2025, 3, 31), 90))
    );
    assert_eq!(
        span(next(&in_may, Period::Quarter, year_end)),
        Some((day(2025, 7, 1), day(2025, 9, 30), 92))
    );
    assert_eq!(
        span(previous(&in_may, Period::Month, year_end)),
        Some((day(2025, 4, 1), day(2025, 4, 30), 30))
    );
    assert_eq!(
        span(next(&in_may, Period::Month, year_end)),
        Some((day(2025, 6, 1), day(2025, 6, 30), 30))
    );
}
