use std::hash::{DefaultHasher, Hash, Hasher};

use super::{Border, Borders, Fill, Font, FontSize, PatternFill, Style, Tint};
use crate::record::{from_json, to_json, RecordError};

/// Every field, each with a value of its own.
const FULL: &str = concat!(
    r##"{"numberFormat":{"code":"0.00%"},"##,
    r##""font":{"name":"Aptos","size":10.5,"color":"#4472c4","bold":true,"italic":false,"##,
    r##""underline":"doubleAccounting","strikethrough":true,"position":"subscript","outline":false,"##,
    r##""shadow":true,"condense":false,"extend":true,"themeFont":"body","family":"swiss","##,
    r##""characterSet":161},"##,
    r##""fill":{"pattern":{"style":"darkUp","lineColor":{"indexed":64},"backgroundColor":{"automatic":true}}},"##,
    r##""borders":{"left":{"style":"hair"},"right":{"style":"none"},"##,
    r##""top":{"style":"double","color":{"theme":"accent6","tint":-0.249977111117893}},"##,
    r##""bottom":{"style":"slantDashDot"},"diagonal":{"line":{"style":"thin"},"up":true,"down":false},"##,
    r##""innerVertical":{"style":"thick"},"innerHorizontal":{"style":"dotted"}},"##,
    r##""alignment":{"horizontal":"centerAcrossSelection","vertical":"top","rotation":{"degrees":-90},"##,
    r##""wrapText":false,"shrinkToFit":true,"indent":250,"relativeIndent":-15,"##,
    r##""justifyLastLine":true,"readingOrder":"rightToLeft"},"##,
    r##""protection":{"locked":false,"formulaHidden":true}}"##,
);

fn style(json: &str) -> Style {
    from_json(json).unwrap()
}

fn error(json: &str) -> Option<RecordError> {
    from_json::<Style>(json).err()
}

#[test]
fn a_style_is_written_as_it_was_read() {
    let others = [
        "{}",
        r#"{"numberFormat":{"builtIn":14}}"#,
        r#"{"fill":{"none":true}}"#,
        r#"{"fill":{"solid":{"theme":"text2","tint":0.7999816888943144}}}"#,
        r#"{"fill":{"pattern":{"lineColor":{"automatic":true}}}}"#,
        r##"{"fill":{"gradient":{"shape":{"angle":45.5},"stops":[{"position":0,"color":"#ffffff"},{"position":1,"color":{"theme":"accent1"}}]}}}"##,
        r#"{"fill":{"gradient":{"shape":{"from":{"left":0.5,"right":0.5,"top":0,"bottom":1}},"stops":[{"position":0.25,"color":{"indexed":0}}]}}}"#,
        r#"{"alignment":{"rotation":{"stacked":true}}}"#,
        r#"{"alignment":{"rotation":{"byContext":true}}}"#,
    ];

    for json in others.into_iter().chain([FULL]) {
        assert_eq!(to_json(&style(json)), json);
    }
}

#[test]
fn a_plain_color_is_a_text_and_one_with_a_tint_says_both() {
    let plain = r##"{"font":{"color":"#4472c4"}}"##;
    let as_object = r##"{"font":{"color":{"rgb":"#4472c4"}}}"##;
    let tinted = r##"{"font":{"color":{"rgb":"#4472c4","tint":-1}}}"##;

    assert_eq!(style(as_object), style(plain));
    assert_ne!(style(tinted), style(plain));
    assert_eq!(to_json(&style(tinted)), tinted);
}

#[test]
fn off_is_not_the_same_as_not_set() {
    for (off, not_set) in [
        (r#"{"font":{"bold":false}}"#, "{}"),
        (r#"{"font":{"underline":"none"}}"#, "{}"),
        (r#"{"fill":{"none":true}}"#, "{}"),
        (r#"{"borders":{"left":{"style":"none"}}}"#, "{}"),
        (r#"{"alignment":{"indent":0}}"#, "{}"),
        (r#"{"alignment":{"rotation":{"degrees":0}}}"#, "{}"),
        (r#"{"protection":{"locked":false}}"#, "{}"),
    ] {
        assert_ne!(style(off), style(not_set), "{off}");
    }
}

#[test]
fn a_part_without_a_setting_is_a_part_left_out() {
    for json in [
        r#"{"font":{},"borders":{},"alignment":{},"protection":{}}"#,
        r#"{"font":null,"fill":null,"borders":null}"#,
        r#"{"borders":{"diagonal":{}}}"#,
        r#"{"font":{"bold":null}}"#,
    ] {
        assert_eq!(style(json), Style::default(), "{json}");
        assert_eq!(to_json(&style(json)), "{}");
    }
}

fn hash_of(json: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    style(json).hash(&mut hasher);
    hasher.finish()
}

#[test]
fn equal_styles_have_one_hash_however_they_were_written() {
    let zero = r#"{"fill":{"gradient":{"shape":{"angle":0},"stops":[{"position":0,"color":{"automatic":true}}]}}}"#;
    let negative_zero = zero.replace(":0", ":-0");

    for (one, other) in [
        (
            r##"{"font":{"size":11,"color":{"rgb":"#4472C4","tint":0}}}"##,
            r##"{"font":{"color":"#4472c4","size":1.1e1}}"##,
        ),
        (zero, &negative_zero),
    ] {
        assert_eq!(style(one), style(other), "{other}");
        assert_eq!(hash_of(one), hash_of(other), "{other}");
    }

    assert_ne!(hash_of(zero), hash_of("{}"));
}

#[test]
fn a_value_excel_cannot_store_is_refused() {
    for (json, field) in [
        (r#"{"font":{"size":0.99}}"#, "font.size"),
        (r#"{"font":{"size":409.6}}"#, "font.size"),
        (r#"{"font":{"size":1e999}}"#, "font.size"),
        (r#"{"font":{"name":""}}"#, "font.name"),
        (
            r#"{"font":{"name":"A name of thirty-two characters!"}}"#,
            "font.name",
        ),
        (r#"{"font":{"characterSet":256}}"#, "font.characterSet"),
        (r#"{"font":{"characterSet":1.5}}"#, "font.characterSet"),
        (r#"{"font":{"underline":"wavy"}}"#, "font.underline"),
        (r#"{"font":{"color":{}}}"#, "font.color"),
        (
            r##"{"font":{"color":{"rgb":"#4472c4","theme":"text1"}}}"##,
            "font.color",
        ),
        (
            r#"{"font":{"color":{"automatic":true,"tint":0.5}}}"#,
            "font.color",
        ),
        (r##"{"font":{"color":{"rgb":"#fff"}}}"##, "font.color.rgb"),
        (
            r##"{"font":{"color":{"rgb":"#+44724"}}}"##,
            "font.color.rgb",
        ),
        (r#"{"font":{"color":{"indexed":82}}}"#, "font.color.indexed"),
        (
            r#"{"font":{"color":{"indexed":8,"tint":1.01}}}"#,
            "font.color.tint",
        ),
        (r#"{"fill":{}}"#, "fill"),
        (
            r#"{"fill":{"none":true,"solid":{"automatic":true}}}"#,
            "fill",
        ),
        (r#"{"fill":{"pattern":{}}}"#, "fill.pattern"),
        (
            r#"{"fill":{"gradient":{"shape":{"angle":0},"stops":[]}}}"#,
            "fill.gradient.stops",
        ),
        (
            r#"{"borders":{"left":{"style":"none","color":{"automatic":true}}}}"#,
            "borders.left",
        ),
        (r#"{"alignment":{"indent":251}}"#, "alignment.indent"),
        (
            r#"{"alignment":{"rotation":{"degrees":91}}}"#,
            "alignment.rotation.degrees",
        ),
        (r#"{"alignment":{"rotation":{}}}"#, "alignment.rotation"),
        (r#"{"numberFormat":{"code":""}}"#, "numberFormat.code"),
        (
            r#"{"numberFormat":{"builtIn":164}}"#,
            "numberFormat.builtIn",
        ),
        (
            r#"{"numberFormat":{"builtIn":1,"code":"0"}}"#,
            "numberFormat",
        ),
    ] {
        let expected = RecordError::InvalidField(field.to_owned());
        assert_eq!(error(json), Some(expected), "{json}");
    }
}

/// What Excel 16.0.20625 saved after it opened a file with the first number.
#[test]
fn tints_and_sizes_go_to_the_step_that_excel_saves() {
    for (opened, saved) in [
        (0.4, 0.399_975_585_192_419_2),
        (0.3, 0.299_996_948_149_052_4),
        (-0.1, -0.099_978_637_043_366_8),
        (0.99999, 0.999_969_481_490_524),
        (0.00002, 0.0),
        (-1.0, -1.0),
    ] {
        let tint = Tint::from_fraction(opened).unwrap();
        assert_eq!(tint.fraction().to_bits(), f64::to_bits(saved), "{opened}");
        assert_eq!(Tint::from_fraction(saved), Some(tint));
    }

    for (opened, saved) in [
        (10.33, 10.3),
        (10.349999, 10.3),
        (10.35, 10.35),
        (9.95, 9.95),
        (1.049, 1.0),
        (409.55, 409.55),
    ] {
        let size = FontSize::from_points(opened).unwrap();
        assert_eq!(size.points().to_bits(), f64::to_bits(saved), "{opened}");
    }
}

#[test]
fn a_line_without_a_color_is_automatic() {
    let left_out = r#"{"borders":{"left":{"style":"thin"}}}"#;
    let named = r#"{"borders":{"left":{"style":"thin","color":{"automatic":true}}}}"#;

    assert_eq!(style(left_out), style(named));
    assert_eq!(to_json(&style(named)), left_out);
}

#[test]
fn a_pattern_fill_sets_something() {
    assert_eq!(PatternFill::new(None, None, None), None);
}

/// A workbook can have 60,000 different styles.
#[test]
fn a_style_stays_small() {
    assert!(size_of::<Style>() <= 200, "{} bytes", size_of::<Style>());
    assert!(size_of::<Font>() <= 56, "{} bytes", size_of::<Font>());
    assert!(size_of::<Fill>() <= 24, "{} bytes", size_of::<Fill>());
    assert!(size_of::<Borders>() <= 80, "{} bytes", size_of::<Borders>());
    assert!(size_of::<Border>() <= 8, "{} bytes", size_of::<Border>());
}
