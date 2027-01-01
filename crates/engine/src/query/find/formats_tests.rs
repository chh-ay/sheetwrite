//! The text Find compares for a formatted number: a cell's style format
//! before its column's, in its column's locale, the formula bar's text under
//! Look in: Formulas, and none for General.

use super::*;

const MONTHS: usize = 12;
const DAYS: usize = 7;

/// A passed locale with German signs and names a test can tell from
/// any other's (`month1`, `mon1`, ...).
fn packed_locale() -> Vec<String> {
    let mut packed = strings(&[
        "x-test",
        ",",
        ".",
        ".",
        "dd.mm.yyyy",
        "hh:mm:ss",
        "1",
        "dddd, d. mmmm yyyy",
        "",
    ]);
    for (prefix, count) in [
        ("month", MONTHS),
        ("mon", MONTHS),
        ("day", DAYS),
        ("dy", DAYS),
    ] {
        packed.extend((1..=count).map(|number| format!("{prefix}{number}")));
    }
    packed
}

/// January 15, 2026 at 9:30.
const MORNING: f64 = 46_037.395_833_333_336;

/// What a test reads for a cell Excel fills with `#`.
const FILLED: &str = "(filled with #)";

/// The text a cell is compared by, [`FILLED`] for a filled one.
fn shown(text: Option<FormattedText>) -> Option<String> {
    text.map(|compared| match compared {
        FormattedText::Shown(shown) => shown,
        FormattedText::Filled => FILLED.to_owned(),
    })
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|&text| text.to_owned()).collect()
}

/// Styles: 0 none, 1 `#,##0.00`, 2 explicit General, 3 `d-mmm-yy`, 4 `0.0%`.
/// Columns: 0 General in US English, 1 `#,##0.00` in de-DE, 2 `0.000`.
fn pass_formats(session: &mut FindSession, sheet: u32, formulas: bool) -> bool {
    session.set_formats(
        sheet,
        packed_locale(),
        strings(&["x-test"]),
        strings(&["#,##0.00", "General", "d-mmm-yy", "0.0%", "0.000"]),
        vec![0, 1, 2, 3, 4],
        vec![0, 1, 5],
        vec![0, 1, 0],
        formulas,
    )
}

/// What `read` answers from the formats of `sheet`, which must be set.
fn read_formats<R>(session: &FindSession, sheet: u32, read: impl FnOnce(&FindFormats) -> R) -> R {
    read(session_formats(session, sheet).expect("formats for the sheet"))
}

fn session_formats(session: &FindSession, sheet: u32) -> Option<&FindFormats> {
    formats_of(&session.formats, SheetHandle::from_raw(sheet))
}

#[test]
fn values_show_the_style_format_else_the_column_format_in_its_locale() {
    let mut session = FindSession::default();
    let sheet = 0;
    assert!(pass_formats(&mut session, sheet, false));
    read_formats(&session, sheet, |values| {
        assert!(!values.formatted(0, 0), "General compares the number");
        assert_eq!(shown(values.text(1234.5, 0, 0)), None);
        assert_eq!(
            shown(values.text(1234.5, 1, 0)).as_deref(),
            Some("1,234.50")
        );
        assert_eq!(
            shown(values.text(1234.5, 0, 1)).as_deref(),
            Some("1.234,50")
        );
        assert_eq!(
            shown(values.text(1234.5, 0, 2)).as_deref(),
            Some("1234.500")
        );
        assert!(!values.formatted(2, 1), "an explicit General style wins");
        assert_eq!(
            shown(values.text(MORNING, 3, 1)).as_deref(),
            Some("15-mon1-26")
        );
        assert_eq!(shown(values.text(-1.0, 3, 0)).as_deref(), Some(FILLED));
        assert!(values.column_may_format(0), "a style can sit in any column");
    });
}

#[test]
fn formulas_show_the_formula_bar_text_for_dates_and_percentages_only() {
    let mut session = FindSession::default();
    let sheet = 0;
    assert!(pass_formats(&mut session, sheet, true));
    read_formats(&session, sheet, |formulas| {
        assert!(formulas.look_in_formulas());
        assert!(!formulas.formatted(1, 1), "the stored number");
        assert_eq!(shown(formulas.text(1234.5, 1, 1)), None);
        assert!(
            !formulas.formatted(0, 2),
            "a number code keeps the stored number"
        );
        assert_eq!(
            shown(formulas.text(MORNING, 3, 1)).as_deref(),
            Some("15.01.2026  09:30:00")
        );
        assert_eq!(
            shown(formulas.text(MORNING.floor(), 3, 1)).as_deref(),
            Some("15.01.2026  00:00:00"),
            "de-DE's formula bar shows a whole date with its time"
        );
        assert_eq!(
            shown(formulas.text(MORNING.floor(), 3, 0)).as_deref(),
            Some("1/15/2026")
        );
        assert_eq!(
            shown(formulas.text(MORNING, 3, 0)).as_deref(),
            Some("1/15/2026  9:30:00 AM")
        );
        assert_eq!(
            shown(formulas.text(0.1234, 4, 1)).as_deref(),
            Some("12,34%")
        );
        assert!(formulas.formatted(3, 0));
        assert_eq!(
            shown(formulas.text(-1.0, 3, 0)),
            None,
            "a date Excel cannot show: the formula bar shows -1"
        );
    });
}

#[test]
fn each_sheet_keeps_its_table_until_it_is_passed_again() {
    let mut session = FindSession::default();
    let [sheet, other] = [0, 1];
    assert!(pass_formats(&mut session, sheet, false));
    let first = read_formats(&session, sheet, FindFormats::generation);
    assert!(session_formats(&session, other).is_none());

    assert!(pass_formats(&mut session, other, true));
    assert_eq!(
        read_formats(&session, sheet, FindFormats::generation),
        first
    );
    assert!(!read_formats(
        &session,
        sheet,
        FindFormats::look_in_formulas
    ));
    assert!(read_formats(&session, other, FindFormats::look_in_formulas));

    assert!(pass_formats(&mut session, sheet, false));
    assert_ne!(
        read_formats(&session, sheet, FindFormats::generation),
        first
    );

    session.end();
    for kept in [sheet, other] {
        assert!(session_formats(&session, kept).is_none());
    }
}

#[test]
fn a_malformed_table_changes_nothing() {
    let mut session = FindSession::default();
    let sheet = 0;
    assert!(pass_formats(&mut session, sheet, false));
    let kept = read_formats(&session, sheet, FindFormats::generation);

    let mut short = packed_locale();
    short.pop();
    assert!(!session.set_formats(
        sheet,
        short,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        false
    ));

    let past_codes = session.set_formats(
        sheet,
        Vec::new(),
        Vec::new(),
        strings(&["0"]),
        vec![2],
        Vec::new(),
        Vec::new(),
        false,
    );
    assert!(!past_codes);

    let past_tags = session.set_formats(
        sheet,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        vec![1],
        false,
    );
    assert!(!past_tags);

    let unknown_language = session.set_formats(
        sheet,
        Vec::new(),
        strings(&["it-IT"]),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        vec![1],
        false,
    );
    assert!(!unknown_language);

    assert_eq!(read_formats(&session, sheet, FindFormats::generation), kept);
}

#[test]
fn a_number_that_no_section_can_show_is_found_by_its_fill() {
    let mut session = FindSession::default();
    let sheet = 0;
    assert!(session.set_formats(
        sheet,
        Vec::new(),
        Vec::new(),
        strings(&["# ?/16?", "[=1]\"Yes\";[=0]\"No\""]),
        vec![1, 2],
        Vec::new(),
        Vec::new(),
        false,
    ));

    read_formats(&session, sheet, |values| {
        for style in [0, 1] {
            assert_eq!(shown(values.text(2.0, style, 0)).as_deref(), Some(FILLED));
            assert!(!values.rules_out(style, 0, ascii_set("#")));
            assert!(values.rules_out(style, 0, ascii_set("x")));
        }
    });
}
