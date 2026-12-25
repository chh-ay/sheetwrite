use super::{read_any, read_entry, read_iso_date, Conventions, DateOrder, Entry, EntryFormat};

pub(crate) fn us() -> Conventions {
    Conventions::us()
}

pub(crate) fn german() -> Conventions {
    Conventions {
        decimal: ',',
        group: '.',
        date_separator: '.',
        date_order: DateOrder::DayMonthYear,
        short_date: "dd.mm.yyyy".to_owned(),
        currency: String::new(),
    }
}

fn french() -> Conventions {
    Conventions {
        decimal: ',',
        group: '\u{202F}',
        date_separator: '/',
        date_order: DateOrder::DayMonthYear,
        short_date: "dd/mm/yyyy".to_owned(),
        currency: String::new(),
    }
}

/// A text, its number and its format code.
type Form<'a> = (&'a str, f64, &'a str);

fn assert_reads(conventions: &Conventions, forms: &[Form<'_>]) {
    for &(text, number, code) in forms {
        let Some(entry) = read_entry(text, conventions) else {
            panic!("{text:?} is a number");
        };

        assert_eq!(entry.number, number, "{text:?}");
        assert_eq!(entry.format.code(conventions), code, "{text:?}");
    }
}

/// Every form as Excel 16.0 (en-US) read it from a file it opened.
#[test]
fn numbers_read_with_excels_value_and_format() {
    assert_reads(
        &us(),
        &[
            ("1", 1.0, ""),
            ("-5", -5.0, ""),
            ("+5", 5.0, ""),
            ("(5)", -5.0, ""),
            (".5", 0.5, ""),
            ("5.", 5.0, ""),
            ("-.5", -0.5, ""),
            ("1.50", 1.5, ""),
            ("1,234", 1234.0, "#,##0"),
            ("1,234,567.89", 1234567.89, "#,##0.00"),
            ("-1,234", -1234.0, "#,##0"),
            ("(1,234.50)", -1234.5, "#,##0.00"),
            ("1e5", 100000.0, "0.00E+00"),
            ("1E+05", 100000.0, "0.00E+00"),
            ("1e-5", 1e-05, "0.00E+00"),
            ("1.5E3", 1500.0, "0.00E+00"),
            ("2E3", 2000.0, "0.00E+00"),
            ("123E5", 12300000.0, "0.00E+00"),
            ("00123", 123.0, ""),
            ("007.5", 7.5, ""),
            ("-007", -7.0, ""),
            ("0", 0.0, ""),
            ("00", 0.0, ""),
            ("0.10", 0.1, ""),
            ("1234567890123456", 1234567890123450.0, ""),
            ("12345678901234567890", 1.23456789012345e+19, ""),
            ("123456789012345", 123456789012345.0, ""),
            ("0.12345678901234567", 0.123456789012345, ""),
            ("1234567890.1234567", 1234567890.12345, ""),
            ("12%", 0.12, "0%"),
            ("12.5%", 0.125, "0.00%"),
            ("1999%", 19.99, "0%"),
            ("16481.67%", 164.8167, "0.00%"),
            ("%12", 0.12, "0%"),
            // Typed as `1/2` into a percent cell, whose editor adds the sign.
            ("1/2%", 0.005, "# ?/?"),
            ("-12%", -0.12, "0%"),
            ("1e2%", 1.0, "0.00E+00"),
            ("12 %", 0.12, "0%"),
            ("$4.50", 4.5, "$#,##0.00_);[Red]($#,##0.00)"),
            ("$4", 4.0, "$#,##0_);[Red]($#,##0)"),
            ("-$4.50", -4.5, "$#,##0.00_);[Red]($#,##0.00)"),
            ("$-4.50", -4.5, "$#,##0.00_);[Red]($#,##0.00)"),
            ("($4.50)", -4.5, "$#,##0.00_);[Red]($#,##0.00)"),
            ("$1,234.50", 1234.5, "$#,##0.00_);[Red]($#,##0.00)"),
            ("$ 5", 5.0, "$#,##0_);[Red]($#,##0)"),
            ("€4", 4.0, "[$€-2] #,##0;[Red]-[$€-2] #,##0"),
            ("€4.50", 4.5, "[$€-2] #,##0.00;[Red]-[$€-2] #,##0.00"),
            ("4 €", 4.0, "#,##0 [$€-1];[Red]-#,##0 [$€-1]"),
            ("1 1/2", 1.5, "# ?/?"),
            ("0 1/2", 0.5, "# ?/?"),
            (" 5", 5.0, ""),
            ("5 ", 5.0, ""),
            ("  5  ", 5.0, ""),
            ("٣", 3.0, ""),
            ("-0", 0.0, ""),
            ("0.1", 0.1, ""),
        ],
    );
}

/// As above. Three recorded forms are left out: `1/2/30`, `Jan-32` and `12-34`
/// followed that machine's Windows setting for two-digit years.
#[test]
fn dates_and_times_read_with_excels_value_and_format() {
    assert_reads(
        &us(),
        &[
            ("1/2/2024", 45293.0, "m/d/yyyy"),
            ("01/02/2024", 45293.0, "m/d/yyyy"),
            ("1/2/24", 45293.0, "m/d/yyyy"),
            ("1/2/29", 47120.0, "m/d/yyyy"),
            ("1-2-2024", 45293.0, "m/d/yyyy"),
            ("2024-01-02", 45293.0, "m/d/yyyy"),
            ("2024-1-2", 45293.0, "m/d/yyyy"),
            ("2024/01/02", 45293.0, "m/d/yyyy"),
            ("2024-01-02 03:04", 45293.12777777778, "m/d/yyyy h:mm"),
            ("2024-01-02 03:04:05", 45293.12783564815, "m/d/yyyy h:mm"),
            ("2024-01-02 03:04:05.678", 45293.12784349537, "mm:ss.0"),
            ("20240102", 20240102.0, ""),
            ("1/15/2026 9:30:00 AM", 46037.395833333336, "m/d/yyyy h:mm"),
            ("1/15/2026 21:30", 46037.895833333336, "m/d/yyyy h:mm"),
            ("5-Mar-2024", 45356.0, "d-mmm-yy"),
            ("5 Mar 2024", 45356.0, "d-mmm-yy"),
            ("March 5, 2024", 45356.0, "d-mmm-yy"),
            ("Mar 5, 2024", 45356.0, "d-mmm-yy"),
            ("Mar 2024", 45352.0, "mmm-yy"),
            ("9:30", 0.3958333333333333, "h:mm"),
            ("9:30:15", 0.39600694444444445, "h:mm:ss"),
            ("9:30:15.5", 0.3960127314814815, "mm:ss.0"),
            ("25:30", 1.0625, "[h]:mm:ss"),
            ("24:00", 1.0, "[h]:mm:ss"),
            ("9:60", 0.4166666666666667, ""),
            ("9 PM", 0.875, "h:mm AM/PM"),
            ("9:30 PM", 0.8958333333333334, "h:mm AM/PM"),
            ("12:00 AM", 0.0, "h:mm AM/PM"),
            ("1900-02-29", 60.0, "m/d/yyyy"),
            ("2/29/1900", 60.0, "m/d/yyyy"),
            ("1/1/1900", 1.0, "m/d/yyyy"),
            ("12/31/9999", 2958465.0, "m/d/yyyy"),
            ("1:2", 0.043055555555555555, "h:mm"),
            ("1-1-1", 36892.0, "m/d/yyyy"),
        ],
    );
}

#[test]
fn a_day_without_a_year_is_in_this_year() {
    for text in [
        "1/2", "3/4", "Jan-26", "Jan 26", "JAN1", "MARCH1", "SEPT2", "SEP2", "DEC10", "MAR-02",
        "2-Mar", "1-1",
    ] {
        let entry = read_entry(text, &us());
        let format = entry.map(|found| found.format);
        assert_eq!(format, Some(EntryFormat::DayMonth), "{text:?}");
    }
}

#[test]
fn other_text_stays_text() {
    for text in [
        "5-",
        "1 000",
        "1,23",
        "12,34,567",
        "1E400",
        "1e",
        "E5",
        "1d5",
        "4.50$",
        "£4",
        "¥5",
        "₹5",
        "13/14",
        "1.2.2024",
        "13/1/2024",
        "31/12/2024",
        "2/30/2024",
        "2024-01-02T03:04:05",
        "2024-01-02T03:04:05Z",
        "2024-01-02T03:04:05.678Z",
        "Tuesday, March 5, 2024",
        "9PM",
        "9:30p",
        "12/31/1899",
        "1/0/1900",
        "1/1/10000",
        "T",
        "yes",
        "#FOO!",
        "=",
        "=foo(",
        "@name",
        "-",
        "+",
        "'5",
        "'text",
        "'=1+1",
        "''5",
        " text",
        "text ",
        "0x10",
        "0b1",
        "Infinity",
        "NaN",
        "null",
        "1_000",
        "1;2",
        "1.2.3",
        "192.168.0.1",
        "555-1234",
        "(555) 123-4567",
        "3E-2A",
        "1E2E3",
        "１２",
        "é",
        "a\"b",
        "a\nb",
        "5%%",
        "1/2/2026%",
        "12:30%",
        "1E+400",
        "1.7976931348623157E308",
        "4.9E-324",
    ] {
        assert_eq!(read_entry(text, &us()), None, "{text:?}");
    }
}

#[test]
fn a_locale_gives_the_signs_and_the_order() {
    assert_reads(
        &german(),
        &[
            ("1,5", 1.5, ""),
            ("1.234,56", 1234.56, "#,##0.00"),
            ("31.12.2024", 45657.0, "dd.mm.yyyy"),
            ("31/12/2024", 45657.0, "dd.mm.yyyy"),
            ("2024-12-31", 45657.0, "dd.mm.yyyy"),
            ("12,5%", 0.125, "0.00%"),
            ("4,50 €", 4.5, "#,##0.00 [$€-1];[Red]-#,##0.00 [$€-1]"),
        ],
    );
    assert_reads(
        &french(),
        &[
            ("1 234,5", 1234.5, "#,##0.00"),
            ("1\u{202F}234\u{A0}567", 1_234_567.0, "#,##0"),
            ("1 1/2", 1.5, "# ?/?"),
            ("31/12/2024", 45657.0, "dd/mm/yyyy"),
        ],
    );
    let day = read_entry("1.5", &german()).map(|entry| entry.format);
    assert_eq!(day, Some(EntryFormat::DayMonth), "1 May");
    for text in ["1.55.5", "12/31/2024", "1,234.5"] {
        assert_eq!(read_entry(text, &german()), None, "{text:?}");
    }

    assert_eq!(read_entry("1.5", &french()), None);
}

#[test]
fn spaces_may_surround_a_number_and_not_a_date() {
    let number = read_entry("  5 ", &us()).map(|entry| entry.number);
    assert_eq!(number, Some(5.0));
    assert_eq!(read_entry(" 1/2/2024 ", &us()), None);
}

#[test]
fn a_date_with_a_time_keeps_both() {
    assert_eq!(
        read_entry("9:30 1/2/2024", &us()),
        Some(Entry {
            number: 45_293.0 + 9.5 / 24.0,
            format: EntryFormat::ShortDateTime,
        })
    );
}

#[test]
fn a_locale_reads_the_sign_of_its_currency() {
    let with = |mut conventions: Conventions, currency: &str| {
        conventions.currency = currency.to_owned();
        conventions
    };

    assert_reads(
        &with(us(), "£"),
        &[
            ("£5", 5.0, "£#,##0"),
            ("-£1,234.50", -1234.5, "£#,##0.00"),
            ("(£5)", -5.0, "£#,##0"),
            ("$5", 5.0, "$#,##0_);[Red]($#,##0)"),
        ],
    );
    assert_reads(&with(us(), "¥"), &[("￥500", 500.0, "¥#,##0")]);
    assert_reads(&with(us(), "CHF"), &[("CHF 5", 5.0, "\"CHF \"#,##0")]);
    assert_reads(
        &with(french(), "kr"),
        &[("1\u{A0}234,50 kr", 1234.5, "#,##0.00\" kr\"")],
    );

    for (currency, text) in [("", "£5"), ("", "¤5"), ("£", "¤5"), ("kr", "5 kronor")] {
        assert_eq!(read_entry(text, &with(us(), currency)), None, "{text:?}");
    }
}

/// Texts of few characters that can stand in a number, an amount or a date,
/// in an order that a small generator gives.
fn generated_texts(count: usize) -> Vec<String> {
    const PARTS: [&str; 16] = [
        "0", "1", "9", "12", "123", "000", "2024", "1899", ",", ",", ".", "-", "$", "-", ":", " ",
    ];
    let mut state = 7_u32;
    let mut next = |limit: usize| {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        usize::try_from(state >> 16).unwrap_or(0) % limit
    };

    (0..count)
        .map(|_| {
            let parts = 1 + next(7);
            (0..parts).map(|_| PARTS[next(PARTS.len())]).collect()
        })
        .collect()
}

/// Reading directly is only faster: each result is what the long way gives.
#[test]
fn common_texts_read_the_same_either_way() {
    let conventions = us();
    let mut common = 0;
    let mut check = |text: &str| {
        let direct = conventions
            .read_common(text)
            .or_else(|| super::iso_date_and_time(text, b' '));
        if direct.is_some() {
            common += 1;
            assert_eq!(direct, read_any(text, &conventions), "{text:?}");
        }
    };

    for text in generated_texts(300_000) {
        check(&text);
    }
    for number in 0..100_000_u32 {
        check(&format!("-${}.{:02}", number * 7, number % 100));
        check(&format!("{}.{number}", number % 991));
        check(&format!(
            "{},{:03}.{}",
            1 + number % 999,
            number % 1000,
            number % 10
        ));
        check(&format!(
            "{}-{:02}-{:02} {:02}:{:02}:{:02}",
            1895 + number % 200,
            number % 14,
            number % 33,
            number % 25,
            number % 61,
            number % 62,
        ));
    }

    assert!(common > 300_000, "{common} common texts");
    assert_eq!(
        read_iso_date("2026-01-15T09:30:15"),
        read_any("2026-01-15 09:30:15", &conventions),
    );
}
