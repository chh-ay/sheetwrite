use super::style_problem;
use crate::record::from_json;
use crate::style::Style;

fn told(json: &str) -> String {
    style_problem(&from_json::<Style>(json).unwrap_err())
}

#[test]
fn a_flat_style_is_told_where_the_property_stands() {
    assert_eq!(
        told(r#"{"bold":true}"#),
        "style.bold doesn't exist. In a style, it is font.bold."
    );
    assert_eq!(
        told(r##"{"backgroundColor":"#ff0000"}"##),
        "style.backgroundColor doesn't exist. In a style, it is fill.solid."
    );
    assert_eq!(
        told(r#"{"sparkle":true}"#),
        "style.sparkle doesn't exist. \
         The fields there are numberFormat, font, fill, borders, alignment, protection."
    );
}

/// A style, the place that is refused, and a part of what is allowed there.
type Refused = (&'static str, &'static str, &'static str);

const REFUSED: &[Refused] = &[
    (r#"{"font":{"size":410}}"#, "font.size", "1 to 409.55"),
    (r#"{"font":{"color":"red"}}"#, "font.color", "#4472c4"),
    (r#"{"font":{"underline":true}}"#, "font.underline", "single"),
    (
        r#"{"numberFormat":"0.00"}"#,
        "numberFormat",
        r#"{"code":"0.00"}"#,
    ),
    (
        r#"{"alignment":{"vertical":"middle"}}"#,
        "alignment.vertical",
        "center",
    ),
    (
        r#"{"alignment":{"rotation":{"degrees":91}}}"#,
        "alignment.rotation.degrees",
        "-90 to 90",
    ),
    (
        r#"{"borders":{"top":{"style":"solid"}}}"#,
        "borders.top",
        "thin",
    ),
];

#[test]
fn a_wrong_value_is_told_what_is_allowed() {
    for (style, field, allowed) in REFUSED {
        let problem = told(style);
        let start = format!("style.{field} has a value that isn't allowed there. It can be ");
        assert!(problem.starts_with(&start), "{problem}");
        assert!(problem.contains(allowed), "{problem}");
    }
}
