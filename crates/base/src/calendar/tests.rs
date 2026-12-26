use crate::calendar::{civil_from_days, days_from_civil, days_in_month, YearMonthDay};

#[test]
fn days_and_dates_lead_to_each_other() {
    for (days, year, month, day) in [
        (-719_528, 0, 1, 1),
        (-25_509, 1900, 2, 28),
        (-25_508, 1900, 3, 1),
        (-1, 1969, 12, 31),
        (0, 1970, 1, 1),
        (11_016, 2000, 2, 29),
        (2_932_896, 9999, 12, 31),
    ] {
        assert_eq!(civil_from_days(days), YearMonthDay { year, month, day });
        assert_eq!(days_from_civil(year, month, day), days);
    }
    assert_eq!(
        [1900, 2000, 2023, 2024].map(|year| days_in_month(year, 2)),
        [28, 29, 28, 29]
    );
}
