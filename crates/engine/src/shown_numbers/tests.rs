use sheetwrite_document::CellInput;

use super::{NumberFormat, NumberFormatter};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::text_entry::TextSource;
use crate::tests::support::test_clock;

/// Cuts a block as the host does.
fn cut(block: &[u8], count: usize) -> Vec<(String, u8)> {
    let (ends, rest) = block.split_at(count * 4);
    let (colors, text) = rest.split_at(count);
    let units: Vec<u16> = std::str::from_utf8(text).unwrap().encode_utf16().collect();
    let mut start = 0;
    ends.as_chunks::<4>()
        .0
        .iter()
        .zip(colors)
        .map(|(&bytes, &color)| {
            let end = usize_from_u32(u32::from_le_bytes(bytes));
            let shown = String::from_utf16(&units[start..end]).unwrap();
            start = end;
            (shown, color)
        })
        .collect()
}

#[test]
fn a_block_holds_each_text_with_its_section_color() {
    let formats = [
        "",
        "0.0%;[Red]-0.0%",
        "m/d/yyyy",
        "[$€-407] 0;[Color 10]0",
        "[$😀]0",
    ]
    .map(|code| NumberFormat { code, locale: "" });
    let cases = [
        (1234.5, 0, "1234.5", 0),
        (-0.5, 1, "-50.0%", 3),
        (-1.0, 2, "#", 0),
        (2469.0, 3, "€ 2469", 0),
        (-7.0, 3, "7", 10),
        (1.0, 4, "😀1", 0),
    ];

    let numbers = cases.map(|(number, ..)| number);
    let indices = cases.map(|(_, index, ..)| index);
    let shown = NumberFormatter::default().show_numbers(&numbers, &indices, &formats, &[]);
    let expected = cases.map(|(.., text, color)| (text.to_owned(), color));
    assert_eq!(cut(&shown.unwrap(), cases.len()), expected);
}

#[test]
fn places_narrow_general_numbers_only() {
    let formats = ["", "0.00"].map(|code| NumberFormat { code, locale: "" });
    let numbers = [1234.5678, 1234.5678, 1234.5678, 1234.5678];
    let shown =
        NumberFormatter::default().show_numbers(&numbers, &[0, 0, 0, 1], &formats, &[6, 3, 0, 3]);
    let expected = ["1234.6", "#", "1234.5678", "1234.57"].map(|text| (text.to_owned(), 0));
    assert_eq!(cut(&shown.unwrap(), numbers.len()), expected);
}

/// Recorded in Excel 16.0, en-US. Kinds: 0 text, 1 number, 2 boolean, 3 error, 4 formula.
#[test]
fn typed_entries_read_as_in_excel() {
    let cases = [
        ("007", 1.0, 7.0, ""),
        ("50%", 1.0, 0.5, "0%"),
        ("1,234", 1.0, 1234.0, "#,##0"),
        ("1 1/2", 1.0, 1.5, "# ?/?"),
        ("3/4/5", 1.0, 38415.0, "m/d/yyyy"),
        (" TRUE ", 0.0, 0.0, ""),
        (" 12-Feb", 1.0, 46_065.0, "d-mmm"),
        ("24Dec ", 1.0, 46_380.0, "d-mmm"),
        (" Dec99", 0.0, 0.0, ""),
        ("true", 2.0, 1.0, ""),
        ("#n/a", 3.0, 0.0, ""),
        ("=1+1", 4.0, 0.0, ""),
        ("+A1", 0.0, 0.0, ""),
        ("1,,234", 0.0, 0.0, ""),
        ("Größe 😀", 0.0, 0.0, ""),
        ("0", 1.0, 0.0, ""),
    ];

    let formatter = NumberFormatter::default();
    let formats = formatter.entry_formats("").unwrap();
    // Tabs stand between the texts, as in a pasted block.
    let text = cases.map(|(text, ..)| text).join("\t");
    let mut start = 0;
    let spans: Vec<u32> = cases
        .iter()
        .flat_map(|(text, ..)| {
            let end = start + u32_from_usize(text.encode_utf16().count());
            let span = [start, end];
            start = end + 1;
            span
        })
        .collect();

    let read = formatter
        .read_entries(
            &text,
            &spans,
            &NumberFormat {
                code: "",
                locale: "",
            },
            test_clock(),
        )
        .unwrap();
    for ((text, kind, number, format), entry) in cases.into_iter().zip(read.chunks(2)) {
        let index = formats.iter().position(|code| code == format).unwrap();
        assert_eq!(
            entry,
            [kind + 8.0 * f64::from(u32_from_usize(index)), number],
            "{text:?}"
        );
    }
}

/// Excel 16.0: a fraction without a whole number is one only beside a number format.
#[test]
fn a_percent_fraction_needs_a_cell_with_a_number_format() {
    let formatter = NumberFormatter::default();
    let reader = formatter.text_reader("");
    let typed = |text: &str, format| reader.input_for(text, format, TextSource::Typed);
    for (text, number) in [
        ("1/2%", 0.005),
        ("3/4%", 0.0075),
        ("50/100%", 0.005),
        ("1/2 %", 0.005),
        ("-1/2%", -0.005),
    ] {
        let as_text = CellInput::Text(text.into());
        let read = |format| typed(text, format).unwrap().input;
        assert_eq!(read(None), as_text, "{text}");
        assert_eq!(read(Some("@")), as_text, "{text}");
        for format in ["0%", "0.00", "# ?/?"] {
            assert_eq!(
                read(Some(format)),
                CellInput::Number(number),
                "{text}, {format}"
            );
        }
    }

    for text in ["1/2/2026%", "1-2%", "12:30%"] {
        let read = typed(text, Some("0%")).unwrap().input;
        assert_eq!(read, CellInput::Text(text.into()));
    }
}

/// Recorded in Excel 16.0 with real keys and as plain text on the clipboard.
#[test]
fn a_text_with_a_blank_in_front_is_read_only_as_a_number() {
    let formatter = NumberFormatter::default();
    let reader = formatter.text_reader("");
    let pasted = TextSource::Pasted {
        brings_format: false,
        runs_formulas: false,
    };
    for source in [TextSource::Typed, pasted] {
        let read = |text: &str| {
            let read = reader.input_for(text, None, source).unwrap();
            (read.input, read.entry_code)
        };
        for (text, number, code) in [
            (" 5", 5.0, ""),
            (" 1,234", 1234.0, "#,##0"),
            (" 15%", 0.15, "0%"),
            (" 1E3", 1000.0, "0.00E+00"),
            (" 0 1/2", 0.5, "# ?/?"),
        ] {
            assert_eq!(
                read(text),
                (CellInput::Number(number), code.into()),
                "{text}"
            );
        }

        for date in [" 2-Jan", " 2 Jan", " 15-Jan"] {
            let (input, code) = read(date);
            assert!(matches!(input, CellInput::Number(_)), "{date}");
            assert_eq!(code, "d-mmm", "{date}");
        }
        for text in [
            " 1/2",
            " -1/2",
            " 1/15/2026",
            " 2026-01-15",
            " Jan 15, 2026",
            " Jan-26",
            " Jan 2",
            " 2-Jan-2026",
            " 10:30",
            " TRUE",
            " #N/A",
        ] {
            assert_eq!(
                read(text),
                (CellInput::Text(text.into()), "".into()),
                "{text}"
            );
        }
    }
}

/// `1.234,5` in Italian is another number in US English, so neither side may guess.
#[test]
fn a_locale_that_was_not_added_shows_and_reads_nothing() {
    let formatter = NumberFormatter::default();
    let past_the_formats = formatter.show_numbers(&[0.25], &[0], &[], &[]);
    assert_eq!(past_the_formats, None);

    let italian = NumberFormat {
        code: "#,##0.00",
        locale: "it-IT",
    };

    assert_eq!(
        formatter.show_numbers(&[1234.5], &[0], &[italian], &[]),
        None
    );
    assert_eq!(
        formatter.read_entries("1,5", &[0, 3], &italian, test_clock()),
        None
    );
    assert_eq!(formatter.entry_formats("it-IT"), None);
    let reader = formatter.text_reader("it-IT");
    assert_eq!(reader.input_for("1,5", None, TextSource::Typed), None);
}
