use super::{StyleId, StyleTable};
use crate::record::from_json;
use crate::style::Style;

/// Every property that can be turned off, on and then off.
const ON_AND_OFF: [(&str, &str); 24] = [
    (
        r#"{"numberFormat":{"code":"0.00"}}"#,
        r#"{"numberFormat":{"builtIn":0}}"#,
    ),
    (
        r##"{"font":{"color":"#ff0000"}}"##,
        r#"{"font":{"color":{"automatic":true}}}"#,
    ),
    (r#"{"font":{"bold":true}}"#, r#"{"font":{"bold":false}}"#),
    (
        r#"{"font":{"italic":true}}"#,
        r#"{"font":{"italic":false}}"#,
    ),
    (
        r#"{"font":{"underline":"double"}}"#,
        r#"{"font":{"underline":"none"}}"#,
    ),
    (
        r#"{"font":{"strikethrough":true}}"#,
        r#"{"font":{"strikethrough":false}}"#,
    ),
    (
        r#"{"font":{"position":"subscript"}}"#,
        r#"{"font":{"position":"baseline"}}"#,
    ),
    (
        r#"{"font":{"outline":true}}"#,
        r#"{"font":{"outline":false}}"#,
    ),
    (
        r#"{"font":{"shadow":true}}"#,
        r#"{"font":{"shadow":false}}"#,
    ),
    (
        r#"{"font":{"condense":true}}"#,
        r#"{"font":{"condense":false}}"#,
    ),
    (
        r#"{"font":{"extend":true}}"#,
        r#"{"font":{"extend":false}}"#,
    ),
    (
        r#"{"font":{"themeFont":"body"}}"#,
        r#"{"font":{"themeFont":"none"}}"#,
    ),
    (
        r##"{"fill":{"solid":"#ffff00"}}"##,
        r#"{"fill":{"none":true}}"#,
    ),
    (
        r#"{"borders":{"left":{"style":"thin"}}}"#,
        r#"{"borders":{"left":{"style":"none"}}}"#,
    ),
    (
        r#"{"borders":{"diagonal":{"line":{"style":"thin"},"up":true}}}"#,
        r#"{"borders":{"diagonal":{"line":{"style":"none"},"up":false}}}"#,
    ),
    (
        r#"{"alignment":{"horizontal":"center"}}"#,
        r#"{"alignment":{"horizontal":"general"}}"#,
    ),
    (
        r#"{"alignment":{"vertical":"top"}}"#,
        r#"{"alignment":{"vertical":"bottom"}}"#,
    ),
    (
        r#"{"alignment":{"rotation":{"degrees":45}}}"#,
        r#"{"alignment":{"rotation":{"degrees":0}}}"#,
    ),
    (
        r#"{"alignment":{"wrapText":true}}"#,
        r#"{"alignment":{"wrapText":false}}"#,
    ),
    (
        r#"{"alignment":{"shrinkToFit":true}}"#,
        r#"{"alignment":{"shrinkToFit":false}}"#,
    ),
    (
        r#"{"alignment":{"indent":2}}"#,
        r#"{"alignment":{"indent":0}}"#,
    ),
    (
        r#"{"alignment":{"readingOrder":"rightToLeft"}}"#,
        r#"{"alignment":{"readingOrder":"byContext"}}"#,
    ),
    (
        r#"{"protection":{"locked":false}}"#,
        r#"{"protection":{"locked":true}}"#,
    ),
    (
        r#"{"protection":{"formulaHidden":true}}"#,
        r#"{"protection":{"formulaHidden":false}}"#,
    ),
];

fn style(json: &str) -> Style {
    from_json(json).unwrap_or_else(|error| panic!("{json}: {error:?}"))
}

#[test]
fn what_is_turned_off_is_off_and_nothing_else_changes() {
    let mut table = StyleTable::default();
    let red = style(r##"{"fill":{"solid":"#ff0000"},"font":{"size":14}}"##);

    for (on, off) in ON_AND_OFF {
        for base in [Style::default(), red.clone()] {
            let before = table.add(base);
            let turned_on = table.changed(before, &style(on));
            assert_ne!(turned_on, before, "{on}");

            let after = table.changed(turned_on, &style(off));
            // The fill of the base is the one that these two replace.
            let expected = if on.contains("fill") && before != StyleId::PLAIN {
                table.add(style(r#"{"font":{"size":14}}"#))
            } else {
                before
            };
            assert_eq!(after, expected, "{off}");
        }
    }
}

/// Such as a cell in a bold column where someone turns bold off.
#[test]
fn a_cell_with_everything_off_is_listed_and_plain() {
    let mut table = StyleTable::default();
    let bold = table.add(style(r#"{"font":{"bold":true}}"#));

    let off = table.changed(bold, &style(r#"{"font":{"bold":false}}"#));
    assert_eq!(off, StyleId::PLAIN);
    assert_eq!(table.add(Style::default()), StyleId::PLAIN);

    // Bold on a cell without any format is the same as a bold cell.
    let on = table.changed(StyleId::NOT_LISTED, &style(r#"{"font":{"bold":true}}"#));
    assert_eq!(on, bold);
}

/// Such as a document of release 0.8.1, where text without an alignment was centered.
#[test]
fn a_workbook_can_have_a_plain_format_of_its_own() {
    let centered = || style(r#"{"alignment":{"vertical":"center"}}"#);
    let mut table = StyleTable::default();
    let bold = table.add(style(r#"{"font":{"bold":true}}"#));
    table.set_plain(centered());

    assert_eq!(table.get(StyleId::PLAIN), Some(&centered()));
    assert_eq!(table.add(centered()), StyleId::PLAIN);
    assert_eq!(table.get(bold), Some(&style(r#"{"font":{"bold":true}}"#)));

    // A change of a cell without a format keeps the text centered.
    let changed = table.changed(StyleId::NOT_LISTED, &style(r#"{"font":{"bold":true}}"#));
    let expected = style(r#"{"font":{"bold":true},"alignment":{"vertical":"center"}}"#);
    assert_eq!(table.get(changed), Some(&expected));

    // Text at the bottom is now a format of its own, and can be taken back.
    let bottom = table.changed(
        StyleId::PLAIN,
        &style(r#"{"alignment":{"vertical":"bottom"}}"#),
    );
    assert_ne!(bottom, StyleId::PLAIN);
    assert_eq!(table.get(bottom), Some(&Style::default()));
    assert_eq!(table.changed(bottom, &centered()), StyleId::PLAIN);
}

#[test]
fn equal_styles_have_one_number_and_every_number_keeps_its_style() {
    let mut table = StyleTable::default();
    let sized = |size: u32| style(&format!(r#"{{"font":{{"size":{size}}}}}"#));

    let numbers: Vec<_> = (1..=400).map(|size| table.add(sized(size))).collect();
    for (size, number) in (1..=400).zip(&numbers) {
        assert_eq!(table.add(sized(size)), *number);
        assert_eq!(table.get(*number), Some(&sized(size)));
    }

    assert_eq!(table.get(StyleId::PLAIN), Some(&Style::default()));
    assert_eq!(table.get(StyleId::NOT_LISTED), None);
    assert_eq!(table.get(StyleId::from_number(1_000)), None);
}
