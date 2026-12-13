//! The text Find compares for a formatted number: a cell's style format
//! before its column's, in its column's locale, the formula bar's text under
//! Look in: Formulas, and none for General.

use super::*;

/// de-DE as the host packs it.
const GERMAN: [&str; LOCALE_FIELDS] = [
    "de-DE",
    ",",
    ".",
    ".",
    "dd.mm.yyyy",
    "hh:mm:ss",
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
    "Jan",
    "Feb",
    "Mrz",
    "Apr",
    "Mai",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Okt",
    "Nov",
    "Dez",
    "Sonntag",
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "So",
    "Mo",
    "Di",
    "Mi",
    "Do",
    "Fr",
    "Sa",
];
/// January 15, 2026 at 9:30.
const MORNING: f64 = 46_037.395_833_333_336;

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|&text| text.to_owned()).collect()
}

/// Styles: 0 none, 1 `#,##0.00`, 2 explicit General, 3 `d-mmm-yy`, 4 `0.0%`.
/// Columns: 0 General in US English, 1 `#,##0.00` in de-DE, 2 `0.000`.
fn pass_formats(store: &CellStore, sheet: u32, formulas: bool) -> bool {
    store.find_texts_formats(
        sheet,
        strings(&GERMAN),
        strings(&["#,##0.00", "General", "d-mmm-yy", "0.0%", "0.000"]),
        vec![0, 1, 2, 3, 4],
        vec![0, 1, 5],
        vec![0, 1, 0],
        formulas,
    )
}

/// What `read` answers from the formats of `sheet`, which must be set.
fn read_formats<R>(store: &CellStore, sheet: u32, read: impl FnOnce(&FindFormats) -> R) -> R {
    with_find_formats(store, SheetHandle::from_raw(sheet), |formats| {
        read(formats.expect("formats for the sheet"))
    })
}

#[test]
fn values_show_the_style_format_else_the_column_format_in_its_locale() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1);
    assert!(pass_formats(&store, sheet, false));
    read_formats(&store, sheet, |values| {
        assert!(!values.formatted(0, 0), "General compares the number");
        assert_eq!(values.text(1234.5, 0, 0), None);
        assert_eq!(values.text(1234.5, 1, 0).as_deref(), Some("1,234.50"));
        assert_eq!(values.text(1234.5, 0, 1).as_deref(), Some("1.234,50"));
        assert_eq!(values.text(1234.5, 0, 2).as_deref(), Some("1234.500"));
        assert!(!values.formatted(2, 1), "an explicit General style wins");
        assert_eq!(values.text(MORNING, 3, 1).as_deref(), Some("15-Jan-26"));
        assert_eq!(values.text(-1.0, 3, 0).as_deref(), Some("#"));
        assert!(values.column_may_format(0), "a style can sit in any column");
    });
}

#[test]
fn formulas_show_the_formula_bar_text_for_dates_and_percentages_only() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1);
    assert!(pass_formats(&store, sheet, true));
    read_formats(&store, sheet, |formulas| {
        assert!(formulas.look_in_formulas());
        assert!(!formulas.formatted(1, 1), "the stored number");
        assert_eq!(formulas.text(1234.5, 1, 1), None);
        assert!(
            !formulas.formatted(0, 2),
            "a number code keeps the stored number"
        );
        assert_eq!(
            formulas.text(MORNING, 3, 1).as_deref(),
            Some("15.01.2026 09:30:00")
        );
        assert_eq!(
            formulas.text(MORNING, 3, 0).as_deref(),
            Some("1/15/2026 9:30:00 AM")
        );
        assert_eq!(formulas.text(0.1234, 4, 1).as_deref(), Some("12,34%"));
    });
}

#[test]
fn each_table_is_for_its_sheet_and_numbered_anew() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1);
    let other = store.add_sheet(3, 1);
    assert!(pass_formats(&store, sheet, false));
    let first = read_formats(&store, sheet, FindFormats::generation);
    with_find_formats(&store, SheetHandle::from_raw(other), |formats| {
        assert!(formats.is_none())
    });
    assert!(pass_formats(&store, sheet, false));
    assert_ne!(read_formats(&store, sheet, FindFormats::generation), first);
    store.find_texts_end();
    with_find_formats(&store, SheetHandle::from_raw(sheet), |formats| {
        assert!(formats.is_none())
    });
}

#[test]
fn a_malformed_table_changes_nothing() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1);
    assert!(pass_formats(&store, sheet, false));
    let kept = read_formats(&store, sheet, FindFormats::generation);
    let mut short = strings(&GERMAN);
    short.pop();
    assert!(!store.find_texts_formats(
        sheet,
        short,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        false
    ));
    let past_codes = store.find_texts_formats(
        sheet,
        Vec::new(),
        strings(&["0"]),
        vec![2],
        Vec::new(),
        Vec::new(),
        false,
    );
    assert!(!past_codes);
    let past_tags = store.find_texts_formats(
        sheet,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        vec![1],
        false,
    );
    assert!(!past_tags);
    assert_eq!(read_formats(&store, sheet, FindFormats::generation), kept);
}
