use super::date_shift::code_shows_date;

#[test]
fn tells_dates_from_times_and_numbers() {
    for date in [
        "yyyy-mm-dd",
        "D.M.",
        "mmm",
        "h:mm d/m",
        "[$-409]mmmm",
        "[Red]mmm;@",
    ] {
        assert!(code_shows_date(date), "{date}");
    }

    for other in [
        "h:mm",
        "mm:ss.0",
        "[h]:mm",
        "[mm]",
        "0.00",
        "#,##0 \"days\"",
        "0\\d",
        "_d0",
        "[Red]0",
        "\"y",
        "[",
    ] {
        assert!(!code_shows_date(other), "{other}");
    }
}
