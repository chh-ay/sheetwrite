use crate::record::{from_json, to_json};
use crate::style::{Color, LineStyle, PaintedDash, Rgb, ThemePalette, Tint};

fn rgb(hex: &str) -> Rgb {
    Rgb::from_hex(hex).unwrap()
}

/// What release 0.8.1 paints for a tinted color.
#[test]
fn a_tint_gives_the_colors_that_were_painted_before() {
    for (plain, tint, expected) in [
        ("#989898", 0.7999816888943144, "#ebebeb"),
        ("#06b7bd", -0.499984740745262, "#035c5f"),
        ("#923c16", 0.5999938962981048, "#eda789"),
        ("#6e5d82", -0.249977111117893, "#534662"),
        ("#3a3a3a", 0.7999816888943144, "#d8d8d8"),
        ("#a4eae9", -0.499984740745262, "#25a29f"),
        ("#e5796e", 0.5999938962981048, "#f5cac5"),
        ("#fd2342", -0.249977111117893, "#d70222"),
        ("#8afcac", 0.05838190862758263, "#91fcb1"),
        ("#ea13ff", -0.5807061983092746, "#670073"),
        ("#fe0f62", -0.9394817957090976, "#110006"),
        ("#121212", 0.34736167485580005, "#646464"),
    ] {
        let tinted = rgb(plain).tinted(Tint::from_fraction(tint).unwrap());
        assert_eq!(tinted, rgb(expected), "{plain} with {tint}");
    }
}

#[test]
fn a_color_is_painted_by_where_it_comes_from() {
    let painted = |json: &str| {
        let color: Color = from_json(json).unwrap();
        color
            .painted(&ThemePalette::default())
            .map(|shown| to_json(&shown))
    };
    let shown = |hex: &str| Some(format!("\"{hex}\""));

    assert_eq!(painted(r##""#4472c4""##), shown("#4472c4"));
    assert_eq!(painted(r#"{"theme":"accent2"}"#), shown("#ed7d31"));
    assert_eq!(painted(r#"{"theme":"text1"}"#), shown("#000000"));
    assert_eq!(painted(r#"{"indexed":2}"#), shown("#ff0000"));
    assert_eq!(painted(r#"{"indexed":10}"#), shown("#ff0000"));
    assert_eq!(painted(r#"{"indexed":63}"#), shown("#333333"));
    assert_eq!(painted(r#"{"indexed":64}"#), None);
    assert_eq!(painted(r#"{"automatic":true}"#), None);
}

#[test]
fn a_line_has_a_width_and_a_dash() {
    for (style, width, dash) in [
        (LineStyle::Thin, 1, PaintedDash::Solid),
        (LineStyle::Thick, 2, PaintedDash::Solid),
        (LineStyle::Dotted, 1, PaintedDash::Dotted),
        (LineStyle::SlantDashDot, 1, PaintedDash::Dashed),
        (LineStyle::MediumDashDot, 2, PaintedDash::Dashed),
    ] {
        let line = style.painted();
        assert_eq!(
            (line.width_in_pixels, line.dash),
            (width, dash),
            "{style:?}"
        );
    }
}
