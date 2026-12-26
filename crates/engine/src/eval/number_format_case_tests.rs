//! TEXT against the recorded number formats in
//! `test/fixtures/number-format-cases.json`.

use super::number_format::{format_number, general_in_places, section_color};
use super::value::format_basic_text;
use crate::types::Value;
use sheetwrite_base::format_code::NumberForm;

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test/fixtures/number-format-cases.json"
));

/// One case: the value, the format code and the text Excel shows.
type Case = (f64, String, String);

/// Reads a JSON string starting at its opening quote; returns the string and
/// the rest of the input. The fixture escapes only quotes and backslashes.
fn json_string(input: &str) -> (String, &str) {
    let mut text = String::new();
    let mut chars = input.char_indices().skip(1);
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' => return (text, &input[index + 1..]),
            '\\' => text.push(chars.next().expect("escape").1),
            _ => text.push(ch),
        }
    }
    panic!("unterminated string");
}

/// The `[value, code, text, note]` rows of the fixture's `cases` array, each
/// on one line or, when long, one item per line.
fn cases() -> Vec<Case> {
    let start = CASES.find("\"cases\"").expect("cases");
    let mut rest = &CASES[start..];
    let mut rows = Vec::new();
    while let Some(open) = rest.find("\n    [") {
        rest = &rest[open + 6..];
        let comma = rest.find(',').expect("value");
        let value = rest[..comma].trim().parse().expect("number");
        rest = rest[comma + 1..].trim_start();
        let (code, after_code) = json_string(rest);
        let (text, after_text) =
            json_string(after_code.trim_start_matches(|ch: char| ch == ',' || ch.is_whitespace()));
        rows.push((value, code, text));
        rest = after_text;
    }
    rows
}

#[test]
fn text_matches_the_shared_cases() {
    let rows = cases();
    assert!(rows.len() > 300, "read {} cases", rows.len());
    let failures: Vec<String> = rows
        .iter()
        .filter_map(|(value, code, expected)| {
            let actual = format_basic_text(&Value::Number(*value), code)
                .unwrap_or_else(|error| error.shown_text().to_owned());
            (&actual != expected)
                .then(|| format!("TEXT({value}, {code:?}) = {actual:?}, expected {expected:?}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        rows.len(),
        failures.join("\n")
    );
}

/// A code comes from a file or a cell. Each of these took the square of its length or more, and 4,000
/// each of `/` and `[s]` took 8.6 seconds. At the length here, that is minutes at least.
#[test]
fn a_long_code_takes_time_in_proportion_to_its_length() {
    const REPEATS: usize = 100_000;
    for (first, second) in [
        ("[", "0"),
        (",", "0"),
        ("/", "0"),
        ("x", "E+"),
        ("x", "/7"),
        ("/", "s"),
        ("/", "[s]"),
        ("[h]", "[s]"),
    ] {
        let code = first.repeat(REPEATS) + &second.repeat(REPEATS);
        // What it shows is no question here, only that it ends.
        drop(format_number(1234.5, &code));
        assert_eq!(section_color(1234.5, &code), 0);
    }
}

#[test]
fn a_format_makes_a_number_a_date_a_time_or_a_percentage() {
    let dates = [
        "yyyy-mm-dd",
        "D.M.",
        "mmm",
        "h:mm d/m",
        "h:mm mmm",
        "[$-409]mmmm",
        "[Red]mmm;@",
        "aaa",
        "bbbb",
        "e",
        "g",
        "[<1]h:mm;d/m/yyyy",
        "0;d/m/yyyy",
        "d/m/yyyy;0",
    ];
    let times = ["h:mm", "mm:ss.0", "[h]:mm", "[mm]", "[Red]s"];
    let percentages = [
        "0%",
        "0.0%_)",
        "0%;-0",
        "0%;;",
        "0;-0%",
        "[Red]0%\" of all\"",
    ];
    let decimals = [
        "General",
        "0.00",
        "#,##0 \"days\"",
        "0\\d",
        "0\"%\"",
        "0\\%",
        "AM/PM",
        "A/P",
        "_d0",
        "@_d",
        "[Red]0",
        "\"y",
        "[",
        "0;0;0;\"on \"d",
    ];

    for (codes, form) in [
        (&dates[..], NumberForm::Date),
        (&times[..], NumberForm::Time),
        (&percentages[..], NumberForm::Percent),
        (&decimals[..], NumberForm::Decimal),
    ] {
        for code in codes {
            assert_eq!(NumberForm::of_code(code), form, "{code}");
        }
    }
}

/// The widths, in characters, from which a cell shows another text.
type Steps = &'static [(usize, &'static str)];

/// Columns 1 to 11 characters wide in Excel 16.0.20625, default font; `#`
/// fills the cell.
const GENERAL_BY_WIDTH: &[(f64, Steps)] = &[
    (12.0, &[(1, "#"), (2, "12")]),
    (
        123.456,
        &[
            (1, "#"),
            (3, "123"),
            (5, "123.5"),
            (6, "123.46"),
            (7, "123.456"),
        ],
    ),
    (0.5, &[(1, "1"), (3, "0.5")]),
    (0.05, &[(1, "0"), (3, "0.1"), (4, "0.05")]),
    (
        1.5e-05,
        &[(1, "0"), (5, "2E-05"), (7, "1.5E-05"), (8, "0.000015")],
    ),
    (
        1.23456e-05,
        &[
            (1, "0"),
            (5, "1E-05"),
            (7, "1.2E-05"),
            (8, "1.23E-05"),
            (9, "1.235E-05"),
            (10, "1.2346E-05"),
            (11, "1.23456E-05"),
        ],
    ),
    (
        1.0 / 3.0,
        &[
            (1, "0"),
            (3, "0.3"),
            (4, "0.33"),
            (5, "0.333"),
            (6, "0.3333"),
            (7, "0.33333"),
            (8, "0.333333"),
            (9, "0.3333333"),
            (10, "0.33333333"),
            (11, "0.333333333"),
        ],
    ),
    (99.995, &[(1, "#"), (3, "100"), (6, "99.995")]),
    (
        999999.5,
        &[(1, "#"), (5, "1E+06"), (7, "1000000"), (8, "999999.5")],
    ),
    (
        1234567.891,
        &[
            (1, "#"),
            (5, "1E+06"),
            (7, "1234568"),
            (9, "1234567.9"),
            (10, "1234567.89"),
            (11, "1234567.891"),
        ],
    ),
    (
        123456789.0,
        &[
            (1, "#"),
            (5, "1E+08"),
            (7, "1.2E+08"),
            (8, "1.23E+08"),
            (9, "123456789"),
        ],
    ),
    (
        12345678901.0,
        &[
            (1, "#"),
            (5, "1E+10"),
            (7, "1.2E+10"),
            (8, "1.23E+10"),
            (9, "1.235E+10"),
            (10, "1.2346E+10"),
            (11, "12345678901"),
        ],
    ),
    (
        123456789012.0,
        &[
            (1, "#"),
            (5, "1E+11"),
            (7, "1.2E+11"),
            (8, "1.23E+11"),
            (9, "1.235E+11"),
            (10, "1.2346E+11"),
            (11, "1.23457E+11"),
        ],
    ),
    (1000000000000000.0, &[(1, "#"), (5, "1E+15")]),
    (
        1.23e+100,
        &[(1, "#"), (6, "1E+100"), (8, "1.2E+100"), (9, "1.23E+100")],
    ),
    (1e-10, &[(1, "0"), (5, "1E-10")]),
    (
        9.99e-101,
        &[(1, "0"), (5, "#"), (6, "1E-100"), (9, "9.99E-101")],
    ),
    (
        45292.75,
        &[(1, "#"), (5, "45293"), (7, "45292.8"), (8, "45292.75")],
    ),
];

#[test]
fn general_shows_the_digits_that_have_a_place() {
    const WIDEST: usize = 11;

    for &(number, steps) in GENERAL_BY_WIDTH {
        for places in 1..=WIDEST {
            let (_, expected) = steps.iter().rfind(|(from, _)| *from <= places).unwrap();
            for (value, sign) in [(number, ""), (-number, "-")] {
                let shown = general_in_places(value, places);
                let wanted = (*expected != "#").then(|| format!("{sign}{expected}"));
                assert_eq!(shown, wanted, "{value} in {places} places");
            }
        }
    }
}
