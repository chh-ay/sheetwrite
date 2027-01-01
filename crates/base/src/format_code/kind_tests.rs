use super::FormatKind;

#[test]
fn a_code_has_one_kind() {
    for (code, kind) in [
        ("0.00", FormatKind::Plain),
        ("#,##0", FormatKind::Plain),
        ("0.00E+00", FormatKind::Scientific),
        // A language and a gap show no currency.
        ("[$-409]0.00", FormatKind::Plain),
        ("0.00_$", FormatKind::Plain),
        ("# ?/?", FormatKind::Fraction),
        ("# ?/16", FormatKind::Fraction),
        ("$#,##0_);[Red]($#,##0)", FormatKind::Currency),
        (r##""$"#,##0.00"##, FormatKind::Currency),
        ("#,##0 €", FormatKind::Currency),
        ("[$CHF-807] 0.00", FormatKind::Currency),
        ("_(* #,##0.00_);_(@_)", FormatKind::Accounting),
        (
            r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#,
            FormatKind::Accounting,
        ),
        ("0%", FormatKind::Percent),
        ("m/d/yyyy", FormatKind::Date),
        ("m/d/yyyy h:mm", FormatKind::Date),
        ("[$-409]h:mm AM/PM", FormatKind::Time),
    ] {
        assert_eq!(FormatKind::of_code(code), kind, "{code}");
    }
}
