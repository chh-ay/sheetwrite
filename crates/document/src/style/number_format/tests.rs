use super::FormatKind;

#[test]
fn tells_what_a_code_shows() {
    let cases = [
        (
            FormatKind::Date,
            "yyyy-mm-dd D.M. mmm [$-409]mmmm [Red]mmm;@",
        ),
        (FormatKind::Time, "h:mm mm:ss.0"),
        (FormatKind::ElapsedTime, "[h]:mm [mm]"),
        (FormatKind::Percent, "0% 0.0%"),
        (FormatKind::Decimal, "0.00 [Red]0.0"),
        (FormatKind::WholeNumber, "0\\d _d0 [Red]0 #,##0"),
        (FormatKind::Text, "@"),
        (FormatKind::General, "General \"y ["),
    ];
    for (kind, codes) in cases {
        for code in codes.split(' ') {
            assert_eq!(FormatKind::of(code), kind, "{code}");
        }
    }

    assert_eq!(FormatKind::of("h:mm d/m"), FormatKind::DateAndTime);
    assert_eq!(FormatKind::of("#,##0 \"days\""), FormatKind::WholeNumber);
}
