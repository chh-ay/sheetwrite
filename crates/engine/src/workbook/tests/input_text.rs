//! The text that a cell's editor opens with, which typed again gives the cell again.

use sheetwrite_base::{CellPos, Col, Row};
use sheetwrite_document::{from_json, CellInput, CellOffset, SheetArea};

use super::*;
use crate::eval::number_format::significant;
use crate::store::view::{ViewMemory, ViewedPart};

/// The last one isn't built in.
const LOCALES: [&str; 5] = ["en-US", "en-GB", "de-DE", "fr-FR", "sv-SE"];

/// A table with one locale. Its names don't matter here.
fn swedish() -> Vec<String> {
    let signs = [
        "sv-SE",
        ",",
        "\u{a0}",
        "-",
        "yyyy-mm-dd",
        "hh:mm:ss",
        "",
        "yyyy-mm-dd",
        "kr",
    ];
    let names = (0..38).map(|place| format!("name{place}"));
    signs.map(str::to_owned).into_iter().chain(names).collect()
}

fn input_text(workbook: &mut Workbook, row: u32, column: u32) -> Option<String> {
    let cell = CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    let sheet_id = SheetId::new("s1").unwrap();
    workbook.input_text(&sheet_id, cell).unwrap()
}

/// A1 holds `value`, in a column with a number locale.
fn with_a1(value: &str, format: &str, locale: &str) -> Workbook {
    let mut workbook = empty();
    assert!(workbook.set_locales(&swedish()));
    let columns =
        format!(r#"[{{"firstIndex":0,"lastIndex":0,"settings":{{"numberLocale":"{locale}"}}}}]"#);
    let of_sheet = DocumentChanges {
        settings: vec![(
            SheetId::new("s1").unwrap(),
            SettingsChange::Columns(from_json(&columns).unwrap()),
        )],
        ..DocumentChanges::default()
    };
    let changes = vec![Change::Document(of_sheet)];
    workbook.make_confirmed(changes).unwrap();

    write(&mut workbook, "Data!A1", value);
    if !format.is_empty() {
        let style = format!(r#"{{"numberFormat":{{"code":"{format}"}}}}"#);
        make(
            &mut workbook,
            &format!(r#"{{"action":"setCellStyle","target":"Data!A1","style":{style}}}"#),
        );
    }
    workbook
}

fn type_again(workbook: &mut Workbook, text: &str) {
    let edit = format!(
        r#"[{{"action":"enterText","target":"Data!A1","text":"{}"}}]"#,
        text.replace('"', "\\\"")
    );
    let result = workbook.edit(edits_from_json(&edit).unwrap(), &EditOptions::default());
    assert_ne!(result.status, EditStatus::Refused, "{text}: {result:?}");
}

/// A number with the 15 digits that a text can hold.
fn content(workbook: &mut Workbook) -> CellInput<'static> {
    let cell = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: from_json(r#""A1""#).unwrap(),
    };
    let block = workbook.typed_content(&cell).unwrap();
    let first = CellOffset { row: 0, column: 0 };
    let held = block.content().unwrap().cell(first).unwrap();
    match CellInput::from_block(held).unwrap() {
        CellInput::Number(number) => CellInput::Number(significant(number)),
        CellInput::Text(text) => CellInput::Text(text.into_owned().into()),
        CellInput::Formula(text) => CellInput::Formula(text.into_owned().into()),
        CellInput::Bool(is_true) => CellInput::Bool(is_true),
        CellInput::Error(error) => CellInput::Error(error),
        CellInput::Blank => CellInput::Blank,
    }
}

/// The texts of Excel's formula bar.
#[test]
fn a_cell_opens_with_the_text_of_the_formula_bar() {
    let half_past_nine = (21.5_f64 / 24.0).to_string();
    for (value, format, locale, expected) in [
        ("46037", "m/d/yyyy", "en-US", "1/15/2026"),
        ("46037", "yyyy-mm-dd", "en-US", "1/15/2026"),
        ("46037", "m/d/yyyy", "en-GB", "15/01/2026"),
        ("46037", "m/d/yyyy", "de-DE", "15.01.2026  00:00:00"),
        (
            "46037.5",
            "m/d/yyyy h:mm",
            "en-US",
            "1/15/2026  12:00:00 PM",
        ),
        (&half_past_nine, "h:mm", "en-US", "9:30:00 PM"),
        (&half_past_nine, "h:mm AM/PM", "en-GB", "21:30:00"),
        ("0", "h:mm AM/PM", "en-US", "12:00:00 AM"),
        ("0.07", "0%", "en-US", "7%"),
        ("0.125", "0%", "de-DE", "12,5%"),
        ("0.07", "0;-0%", "en-US", "7%"),
        ("1234.5", "#,##0.00", "en-US", "1234.5"),
        ("1234.5", "#,##0.00", "de-DE", "1234,5"),
        // Excel can't show this date.
        ("-3", "m/d/yyyy", "en-US", "-3"),
        ("0.1234567890123456", "", "en-US", "0.123456789012346"),
        ("true", "", "de-DE", "TRUE"),
        (r##"{"error":"#N/A"}"##, "", "en-US", "#N/A"),
        (r#"{"formula":"=SUM(B1:B2)"}"#, "0%", "de-DE", "=SUM(B1:B2)"),
    ] {
        let mut workbook = with_a1(value, format, locale);
        let shown = input_text(&mut workbook, 0, 0);
        assert_eq!(
            shown.as_deref(),
            Some(expected),
            "{value} {format} {locale}"
        );
    }
}

/// Only where the text would make something else of the cell.
#[test]
fn a_text_gets_an_apostrophe_where_it_needs_one() {
    for (text, format, locale, expected) in [
        ("North", "", "en-US", "North"),
        ("007", "", "en-US", "'007"),
        ("007", "@", "en-US", "007"),
        ("15.01.2026", "", "de-DE", "'15.01.2026"),
        ("15.01.2026", "", "en-US", "15.01.2026"),
        ("TRUE", "", "en-US", "'TRUE"),
        ("#N/A", "", "en-US", "'#N/A"),
        ("=A2", "", "en-US", "'=A2"),
        ("+A2", "", "en-US", "'+A2"),
        ("+A2", "@", "en-US", "+A2"),
        ("- a note", "", "en-US", "- a note"),
        ("'quoted", "", "en-US", "''quoted"),
    ] {
        let value = format!(r#"{{"text":"{text}"}}"#);
        let mut workbook = with_a1(&value, format, locale);
        let before = content(&mut workbook);
        let shown = input_text(&mut workbook, 0, 0).unwrap();
        assert_eq!(shown, expected, "{text} {format} {locale}");

        type_again(&mut workbook, &shown);
        assert_eq!(content(&mut workbook), before, "{text} {format} {locale}");
    }
}

#[test]
fn typing_the_text_of_a_number_again_keeps_the_number() {
    let formats = [
        "",
        "0.00",
        "#,##0.00",
        "0%",
        "0.00%",
        "m/d/yyyy",
        "m/d/yyyy h:mm",
        "h:mm",
    ];
    let numbers = [
        0.0,
        5.0,
        -3.0,
        0.25,
        1.5,
        12.34,
        1234.5,
        1_234_567.891,
        45_000.0,
        46_037.5,
        46_037.395_833_333_336,
        -0.07,
        1e21,
        1e-7,
        1.0 / 3.0,
        2_958_465.99,
    ];

    for locale in LOCALES {
        for format in formats {
            for number in numbers {
                let mut workbook = with_a1(&number.to_string(), format, locale);
                let before = content(&mut workbook);
                let shown = input_text(&mut workbook, 0, 0).unwrap();
                type_again(&mut workbook, &shown);
                let place = format!("{number} {format} {locale}: {shown}");
                assert_eq!(content(&mut workbook), before, "{place}");
            }
        }
    }
}

fn shown_a1(workbook: &Workbook, memory: &mut ViewMemory) -> String {
    let part = ViewedPart {
        sheet_id: SheetId::new("s1").unwrap(),
        rows: vec![Row::new(0).unwrap()],
        columns: vec![Col::new(0).unwrap()],
    };
    workbook.view(&[part], memory).unwrap()[0].texts.clone()
}

/// The memory of the grid that draws it has the text from before.
#[test]
fn a_locale_counts_from_the_moment_it_is_passed() {
    let type_2_5 = r#"[{"action":"enterText","target":"Data!A1","text":"2,5"}]"#;
    let typed = |workbook: &mut Workbook| {
        let edits = edits_from_json(type_2_5).unwrap();
        workbook.edit(edits, &EditOptions::default()).status
    };
    let mut memory = ViewMemory::default();
    let mut workbook = with_a1("1.5", "", "sv-SE");
    assert!(workbook.set_locales(&[]));
    assert_eq!(shown_a1(&workbook, &mut memory), "1.5");
    assert_eq!(input_text(&mut workbook, 0, 0).as_deref(), Some("1.5"));
    assert_eq!(typed(&mut workbook), EditStatus::Refused);

    let version = workbook.version();
    assert!(workbook.set_locales(&swedish()));
    assert!(!workbook.set_locales(&swedish()[1..]), "not whole");
    assert_eq!(workbook.version(), version);
    assert_eq!(shown_a1(&workbook, &mut memory), "1,5");
    assert_eq!(input_text(&mut workbook, 0, 0).as_deref(), Some("1,5"));
    assert_eq!(typed(&mut workbook), EditStatus::Changed);
    assert_eq!(shown_a1(&workbook, &mut memory), "2,5");
}

/// A header keeps a number as the text that somebody wrote.
#[test]
fn a_header_like_a_number_needs_no_apostrophe() {
    let mut workbook = with_table();
    type_again(&mut workbook, "2026");
    assert_eq!(content(&mut workbook), CellInput::Text("2026".into()));
    assert_eq!(input_text(&mut workbook, 0, 0).as_deref(), Some("2026"));
}

/// Typed without its apostrophe, this text would bring the workbook a date format.
#[test]
fn a_question_changes_nothing() {
    let mut workbook = with_a1(r#"{"text":"1/15/2026"}"#, "", "en-US");
    let version = workbook.version();
    let saved = workbook.store().memory_state().unwrap();
    input_text(&mut workbook, 0, 0);
    assert_eq!(workbook.version(), version);
    assert!(workbook.store().memory_state().unwrap() == saved);
}

#[test]
fn a_cell_that_a_formula_elsewhere_fills_is_blank() {
    let mut workbook = with_a1(r#"{"formula":"=SEQUENCE(3)"}"#, "", "en-US");
    let shown = [0, 1, 2].map(|row| input_text(&mut workbook, row, 0));
    let expected = ["=SEQUENCE(3)", "", ""].map(|text| Some(text.to_owned()));
    assert_eq!(shown, expected);
}

#[test]
fn a_cell_below_the_used_ones_is_blank_and_a_missing_sheet_is_told() {
    let mut workbook = empty();
    assert_eq!(input_text(&mut workbook, 100_000, 50).as_deref(), Some(""));

    let sheet_id = SheetId::new("s9").unwrap();
    let cell = CellPos {
        row: Row::new(0).unwrap(),
        col: Col::new(0).unwrap(),
    };
    let problem = workbook.input_text(&sheet_id, cell).unwrap_err();
    assert_eq!(problem.code, ProblemCode::SheetNotFound);
}
