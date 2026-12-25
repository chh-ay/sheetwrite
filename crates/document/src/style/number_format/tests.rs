use super::BuiltInFormat;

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
