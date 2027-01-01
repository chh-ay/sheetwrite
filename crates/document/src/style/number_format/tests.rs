use super::{BuiltInFormat, NumberFormat};

/// Recorded in Excel 16.0 (English, US) from files that hold only the numbers.
#[test]
fn a_built_in_number_shows_a_date_where_excel_shows_one() {
    let dates = (0..=163).filter(|&number| {
        BuiltInFormat::new(number).is_some_and(|format| NumberFormat::BuiltIn(format).shows_date())
    });

    let expected = (14..=17)
        .chain([22])
        .chain(27..=31)
        .chain([36])
        .chain(50..=58);
    assert!(dates.eq(expected));
}

#[test]
fn a_similar_format_shows_the_same_kind_of_value() {
    let cases = [
        (14, "yyyy-mm-dd"),
        (14, "[$-409]mmmm"),
        (22, "dd.mm.yyyy hh:mm"),
        (21, "h:mm AM/PM"),
        (46, "[h]:mm"),
        (10, "0.0%\"!\""),
        (4, "0.0\" kg\""),
        (4, "# ?/?"),
        (4, "#,##0 \"days\""),
    ];
    for (number, code) in cases {
        let similar = BuiltInFormat::similar_to(code);
        assert_eq!(similar.get(), number, "{code}");
    }
}
