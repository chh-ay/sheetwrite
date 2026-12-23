//! The engine's locale formatter against the shared cases in
//! `test/fixtures/number-locale-cases.json`, which the TypeScript
//! `formatNumber` and `formulaBarText` read too.

use super::number_locale::{NumberLocale, NumberLocales};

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

fn names<const N: usize>(json: &Json) -> [String; N] {
    let names: Vec<String> = text(json).split('|').map(str::to_owned).collect();
    names.try_into().expect("name count")
}

/// The fixture's locales, as the host would pass them once per session.
fn locales(fixture: &Json) -> NumberLocales {
    NumberLocales::new(field(fixture, "locales").iter().map(|locale| {
        let parts = row(locale);
        (
            text(&parts[0]).to_owned(),
            NumberLocale {
                decimal: text(&parts[1]).to_owned(),
                group: text(&parts[2]).to_owned(),
                date_separator: text(&parts[3]).to_owned(),
                short_date: text(&parts[4]).to_owned(),
                long_time: text(&parts[5]).to_owned(),
                long_date: "dddd, d. mmmm yyyy".to_owned(),
                currency: String::new(),
                month_names: names(&parts[6]),
                month_abbreviations: names(&parts[7]),
                day_names: names(&parts[8]),
                day_abbreviations: names(&parts[9]),
                whole_date_shows_time: matches!(parts[10], Json::Bool(true)),
            },
        )
    }))
}

#[test]
fn cells_show_the_shared_locale_cases() {
    let (fixture, _) = value(FIXTURE);
    let table = locales(&fixture);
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
            let actual = table.cell_text(value, Some(code), Some(tag));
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

#[test]
fn formula_bar_shows_the_shared_locale_cases() {
    let (fixture, _) = value(FIXTURE);
    let table = locales(&fixture);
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
                .formula_bar_text(value, code, Some(tag))
                .unwrap_or_else(|| value.to_string());
            (actual != expected)
                .then(|| format!("{tag} {value} {code:?} = {actual:?}, expected {expected:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
