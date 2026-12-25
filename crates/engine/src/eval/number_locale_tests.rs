//! The engine's locale formatter against the shared cases in
//! `test/fixtures/number-locale-cases.json`.

use super::number_format::format_number;
use super::number_locale::{ExcelLocale, Names, NumberLocale, NumberLocales, EXCEL_LOCALES};

const FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/fixtures/number-locale-cases.json"
));

/// A JSON value of the fixture: it holds only these.
#[derive(Debug)]
enum Json {
    Text(String),
    Number(f64),
    List(Vec<Self>),
    Object(Vec<(String, Self)>),
    Bool(bool),
}

/// Reads one JSON value at the start of `input`; returns it and the rest.
fn value(input: &str) -> (Json, &str) {
    let trimmed = input.trim_start();
    match trimmed.as_bytes()[0] {
        b'"' => string(trimmed),
        b'[' => list(trimmed),
        b'{' => object(trimmed),
        b't' => (Json::Bool(true), &trimmed["true".len()..]),
        b'f' => (Json::Bool(false), &trimmed["false".len()..]),
        _ => {
            let end = trimmed
                .find(|ch: char| !(ch.is_ascii_digit() || "+-.eE".contains(ch)))
                .unwrap_or(trimmed.len());
            (
                Json::Number(trimmed[..end].parse().expect("number")),
                &trimmed[end..],
            )
        }
    }
}

/// A string starting at its opening quote; the fixture escapes only quotes and backslashes.
fn string(input: &str) -> (Json, &str) {
    let mut text = String::new();
    let mut chars = input.char_indices().skip(1);
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' => return (Json::Text(text), &input[index + 1..]),
            '\\' => text.push(chars.next().expect("escape").1),
            _ => text.push(ch),
        }
    }
    panic!("unterminated string");
}

/// The text after a separating comma, if there is one.
fn after_comma(input: &str) -> &str {
    let trimmed = input.trim_start();
    trimmed.strip_prefix(',').unwrap_or(trimmed).trim_start()
}

fn list(input: &str) -> (Json, &str) {
    let mut rest = input[1..].trim_start();
    let mut items = Vec::new();
    while !rest.starts_with(']') {
        let (item, next) = value(rest);
        items.push(item);
        rest = after_comma(next);
    }
    (Json::List(items), &rest[1..])
}

fn object(input: &str) -> (Json, &str) {
    let mut rest = input[1..].trim_start();
    let mut fields = Vec::new();
    while !rest.starts_with('}') {
        let (Json::Text(key), colon) = string(rest) else {
            panic!("key");
        };
        let (item, next) = value(colon.trim_start().strip_prefix(':').expect(":"));
        fields.push((key, item));
        rest = after_comma(next);
    }
    (Json::Object(fields), &rest[1..])
}

fn field<'a>(json: &'a Json, name: &str) -> &'a [Json] {
    let Json::Object(fields) = json else {
        panic!("object");
    };
    match fields.iter().find(|(key, _)| key == name) {
        Some((_, Json::List(items))) => items,
        _ => panic!("no list {name}"),
    }
}

fn text(json: &Json) -> &str {
    let Json::Text(text) = json else {
        panic!("text");
    };
    text
}

fn number(json: &Json) -> f64 {
    let Json::Number(number) = json else {
        panic!("number");
    };
    *number
}

fn row(json: &Json) -> &[Json] {
    let Json::List(items) = json else {
        panic!("row");
    };
    items
}

fn joined<const COUNT: usize>(names: &Names<COUNT>) -> String {
    let all: Vec<&str> = (0..COUNT).map(|index| names.get(index)).collect();
    all.join("|")
}

#[test]
fn excels_locales_are_those_read_off_in_excel() {
    let (fixture, _) = value(FIXTURE);
    let read_off = field(&fixture, "locales").iter().map(|parts| {
        let texts: Vec<String> = row(parts)[..10]
            .iter()
            .map(|part| text(part).to_owned())
            .collect();
        (texts, matches!(row(parts)[10], Json::Bool(true)))
    });

    let known = EXCEL_LOCALES.iter().map(|ExcelLocale { tag, locale, .. }| {
        let signs = [
            &locale.decimal,
            &locale.group,
            &locale.date_separator,
            &locale.short_date,
            &locale.long_time,
        ];
        let names = [
            joined(&locale.month_names),
            joined(&locale.month_abbreviations),
            joined(&locale.day_names),
            joined(&locale.day_abbreviations),
        ];

        let mut texts = vec![(*tag).to_owned()];
        texts.extend(signs.map(ToString::to_string));
        texts.extend(names);
        (texts, locale.whole_date_shows_time)
    });

    assert_eq!(known.collect::<Vec<_>>(), read_off.collect::<Vec<_>>());
}

/// TEXT(45000.123, code) in Excel 16.0.20625 with Windows in US English.
#[test]
fn text_shows_the_names_of_the_language_its_code_names() {
    for (code, shown) in [
        ("[$-407]mmmm", "März"),
        ("[$-407]mmm", "Mrz"),
        ("[$-407]dddd", "Mittwoch"),
        ("[$-407]ddd", "Mi"),
        ("[$-7]mmmm", "März"),
        ("[$-409]mmmm", "March"),
        ("[$-40C]mmmm", "mars"),
        ("[$-40C]dddd", "mercredi"),
        ("[$-407]#,##0.00", "45,000.12"),
        ("[$-F800]dddd, mmmm dd, yyyy", "Wednesday, March 15, 2023"),
        ("[$-F400]h:mm:ss AM/PM", "2:57:07 AM"),
    ] {
        assert_eq!(
            format_number(45_000.123, code),
            Ok(Some(shown.to_owned())),
            "{code}"
        );
    }
}

#[test]
fn cells_show_the_shared_locale_cases() {
    let (fixture, _) = value(FIXTURE);
    let table = NumberLocales::default();

    let cases = field(&fixture, "cases");
    assert!(cases.len() > 1_000, "read {} cases", cases.len());
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let parts = row(case);
            let (tag, value, code, expected) = (
                text(&parts[0]),
                number(&parts[1]),
                text(&parts[2]),
                text(&parts[3]),
            );
            let actual = table.get(tag).unwrap().cell_text(value, code);
            (actual != expected)
                .then(|| format!("{tag} {value} {code:?} = {actual:?}, expected {expected:?}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Excel 16.0 adds its sign to `7` typed into these, and F2 shows it.
#[test]
fn the_formula_bar_shows_percent_for_a_sign_in_any_section() {
    for code in [
        "0%",
        "0%;;",
        "0;-0%",
        "General;0%",
        "0.0%;[Red]-0.0%",
        "0%_)",
    ] {
        let shown = NumberLocale::us().formula_bar_text(0.07, code);
        assert_eq!(shown.as_deref(), Some("7%"), "{code}");
    }
    for code in ["0\" %\"", "0\\%", "0.00"] {
        assert_eq!(
            NumberLocale::us().formula_bar_text(0.07, code),
            None,
            "{code}"
        );
    }
}

#[test]
fn formula_bar_shows_the_shared_locale_cases() {
    let (fixture, _) = value(FIXTURE);
    let table = NumberLocales::default();

    let failures: Vec<String> = field(&fixture, "formulaBar")
        .iter()
        .filter_map(|case| {
            let parts = row(case);
            let (tag, value, code, expected) = (
                text(&parts[0]),
                number(&parts[1]),
                text(&parts[2]),
                text(&parts[3]),
            );
            // `None`: the formula bar shows the number as stored.
            let actual = table
                .get(tag)
                .unwrap()
                .formula_bar_text(value, code)
                .unwrap_or_else(|| value.to_string());
            (actual != expected)
                .then(|| format!("{tag} {value} {code:?} = {actual:?}, expected {expected:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
