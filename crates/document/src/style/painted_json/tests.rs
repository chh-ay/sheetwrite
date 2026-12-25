use crate::record::from_json;
use crate::style::{Style, ThemePalette};

fn painted(json: &str) -> String {
    let style: Style = from_json(json).unwrap_or_else(|error| panic!("{json}: {error:?}"));
    style.painted_as_json(&ThemePalette::default())
}

/// What both forms say about the same cell. The painted one is what the painters of
/// release 0.8.1 read.
/// A style, and what the painter gets without the braces.
const PROPERTIES: &[(&str, &str)] = &[
    ("{}", r#""verticalAlign":"bottom""#),
    (
        r#"{"font":{"bold":true,"italic":true}}"#,
        r#""bold":true,"italic":true,"verticalAlign":"bottom""#,
    ),
    (
        r#"{"font":{"underline":"single"}}"#,
        r#""underline":true,"verticalAlign":"bottom""#,
    ),
    (
        r#"{"font":{"underline":"double"}}"#,
        r#""underline":"double","verticalAlign":"bottom""#,
    ),
    (
        r#"{"font":{"strikethrough":true}}"#,
        r#""strikethrough":true,"verticalAlign":"bottom""#,
    ),
    (
        r#"{"font":{"name":"Aptos","size":10.5}}"#,
        r#""fontSize":14,"fontFamily":"Aptos","verticalAlign":"bottom""#,
    ),
    (
        r#"{"font":{"color":{"theme":"accent1"}}}"#,
        r##""color":"#4472c4","verticalAlign":"bottom""##,
    ),
    (
        r#"{"font":{"color":{"theme":"text1"}}}"#,
        r#""verticalAlign":"bottom""#,
    ),
    (
        r##"{"font":{"color":{"theme":"text1"}},"fill":{"solid":"#ffff00"}}"##,
        r##""color":"#000000","backgroundColor":"#ffff00","verticalAlign":"bottom""##,
    ),
    (
        r##"{"fill":{"solid":"#ffff00"}}"##,
        r##""backgroundColor":"#ffff00","verticalAlign":"bottom""##,
    ),
    (
        r##"{"fill":{"pattern":{"style":"darkUp","lineColor":"#ff0000","backgroundColor":{"automatic":true}}}}"##,
        r##""patternStyle":"darkUp","patternColor":"#ff0000","verticalAlign":"bottom""##,
    ),
    (
        r##"{"fill":{"gradient":{"shape":{"angle":45},"stops":[{"position":0,"color":"#ffffff"},{"position":1,"color":{"theme":"text1"}}]}}}"##,
        r##""gradientFill":{"degree":45,"stops":[{"position":0,"color":"#ffffff"},{"position":1,"color":"#000000"}]},"verticalAlign":"bottom""##,
    ),
    (
        r#"{"alignment":{"horizontal":"right","vertical":"center"}}"#,
        r#""align":"right","verticalAlign":"middle""#,
    ),
    (
        r#"{"alignment":{"vertical":"top","indent":2,"shrinkToFit":true,"wrapText":true}}"#,
        r#""verticalAlign":"top","indent":2,"shrinkToFit":true,"wrap":true"#,
    ),
    (
        r#"{"alignment":{"rotation":{"degrees":-45}}}"#,
        r#""verticalAlign":"bottom","textRotation":-45"#,
    ),
    (
        r#"{"alignment":{"rotation":{"stacked":true}}}"#,
        r#""verticalAlign":"bottom","textRotation":"vertical""#,
    ),
    (
        r#"{"numberFormat":{"builtIn":10}}"#,
        r#""verticalAlign":"bottom","numberFormat":"0.00%""#,
    ),
    (
        r#"{"numberFormat":{"code":"0 \"kg\""}}"#,
        r#""verticalAlign":"bottom","numberFormat":"0 \"kg\"""#,
    ),
    (
        r##"{"borders":{"top":{"style":"medium","color":"#ff0000"},"left":{"style":"none"}}}"##,
        r##""verticalAlign":"bottom","border":{"top":{"color":"#ff0000","width":2,"style":"solid"}}"##,
    ),
    (
        r#"{"borders":{"diagonal":{"line":{"style":"dotted"},"up":true}}}"#,
        r#""verticalAlign":"bottom","border":{"diagonal":{"width":1,"style":"dotted","up":true}}"#,
    ),
];

#[test]
fn every_property_reaches_the_painter() {
    for (style, expected) in PROPERTIES {
        assert_eq!(painted(style), format!("{{{expected}}}"), "{style}");
    }
}
