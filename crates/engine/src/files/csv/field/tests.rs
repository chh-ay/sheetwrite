use super::{convert, convert_typed, is_identifier, ColumnType, Convert, FieldValue};
use crate::calculate::text_entry::tests::german;
use crate::calculate::text_entry::tests::us;
use crate::calculate::text_entry::Entry;
use crate::calculate::text_entry::EntryFormat;
use crate::value::types::FormulaError;

fn number(value: f64, format: EntryFormat) -> FieldValue {
    FieldValue::Entry(Entry {
        number: value,
        format,
    })
}

fn keep_identifiers(text: &str) -> FieldValue {
    convert(text, Convert::KeepIdentifiers, &us())
}

#[test]
fn unambiguous_fields_are_converted() {
    for (text, value) in [
        ("0", number(0.0, EntryFormat::General)),
        ("-12.50", number(-12.5, EntryFormat::General)),
        (".5", number(0.5, EntryFormat::General)),
        (" 7 ", number(7.0, EntryFormat::General)),
        (
            "123456789012345",
            number(123_456_789_012_345.0, EntryFormat::General),
        ),
        (
            "0.1234567890123456",
            number(0.123_456_789_012_345_6, EntryFormat::General),
        ),
        ("1.5E-7", number(1.5e-7, EntryFormat::Scientific)),
        ("1E+05", number(100_000.0, EntryFormat::Scientific)),
        ("7%", number(0.07, EntryFormat::Percent)),
        ("12.5%", number(0.125, EntryFormat::PercentDecimals)),
        ("1,234.50", number(1234.5, EntryFormat::GroupedDecimals)),
        ("$4.50", number(4.5, EntryFormat::DollarDecimals)),
        ("2024-01-02", number(45_293.0, EntryFormat::ShortDate)),
        ("1/2/2024", number(45_293.0, EntryFormat::ShortDate)),
        ("5-Mar-2024", number(45_356.0, EntryFormat::DayMonthYear)),
        ("9:30", number(9.5 / 24.0, EntryFormat::Time)),
        ("true", FieldValue::Boolean(true)),
        ("#n/a", FieldValue::Error(FormulaError::Na)),
    ] {
        assert_eq!(keep_identifiers(text), value, "{text:?}");
    }
}

#[test]
fn text_that_excel_damages_stays_text() {
    for text in [
        "00123",
        "007.5",
        "1234567890123456",
        "+15551234",
        "2E3",
        "MARCH1",
        "SEP2",
        "1/2",
        "3-4",
        "12-34",
        "1/2/24",
        "Jan-26",
        "4:3",
        "9:60",
        "(5)",
        "1 1/2",
        "5.",
        "=1+1",
        "-A1",
        "@a",
        "1E400",
        "2024-01-02T03:04:05Z",
        "192.168.0.1",
        "3,14159",
        "0,333",
        "1234,567",
        "$3,14159",
        "",
        " ",
        "-",
    ] {
        assert_eq!(keep_identifiers(text), FieldValue::Text, "{text:?}");
    }
}

#[test]
fn only_digits_that_a_number_loses_are_identifiers() {
    for text in ["00123", "-007", "1234567890123456", "+15551234", "2E3"] {
        assert!(is_identifier(text, &us()), "{text:?}");
    }

    for text in [
        "0", "0.5", "123", "1.5E3", "1E+05", "007.5", "MARCH1", "1/2", "x1",
    ] {
        assert!(!is_identifier(text, &us()), "{text:?}");
    }
}

#[test]
fn excel_reads_every_field_as_when_it_opens_the_file() {
    for (text, value) in [
        ("00123", number(123.0, EntryFormat::General)),
        (
            "1234567890123456",
            number(1_234_567_890_123_450.0, EntryFormat::General),
        ),
        ("2E3", number(2000.0, EntryFormat::Scientific)),
        ("=1+1", FieldValue::Formula),
        ("+A1", FieldValue::Formula),
        ("@SUM(1)", FieldValue::Formula),
        ("@name", FieldValue::Text),
        (
            &"1".repeat(255),
            number(1.111_111_111_111_11e254, EntryFormat::General),
        ),
        (&"1".repeat(256), FieldValue::Text),
        (&format!("={}1", "1+".repeat(150)), FieldValue::Formula),
        ("=", FieldValue::Text),
        ("-", FieldValue::Text),
        (" TRUE ", FieldValue::Text),
        (" =1+1", FieldValue::Text),
        ("TRUE", FieldValue::Boolean(true)),
        ("٣", number(3.0, EntryFormat::General)),
    ] {
        assert_eq!(convert(text, Convert::LikeExcel, &us()), value, "{text:?}");
    }

    assert_eq!(convert("5", Convert::TextOnly, &us()), FieldValue::Text);
}

#[test]
fn a_column_type_takes_every_form_of_its_type() {
    let typed = |text, column_type| convert_typed(text, column_type, &us());
    for (text, column_type, value) in [
        ("00123", ColumnType::Text, Some(FieldValue::Text)),
        (
            "00123",
            ColumnType::Number,
            Some(number(123.0, EntryFormat::General)),
        ),
        (
            "+5",
            ColumnType::Number,
            Some(number(5.0, EntryFormat::General)),
        ),
        ("1/2/2024", ColumnType::Number, None),
        ("n/a", ColumnType::Number, None),
        (
            "1,234",
            ColumnType::Number,
            Some(number(1234.0, EntryFormat::Grouped)),
        ),
        ("3,14159", ColumnType::Number, None),
        (
            "2024-01-02T12:00:00",
            ColumnType::Date,
            Some(number(45_293.5, EntryFormat::ShortDateTime)),
        ),
        ("45293", ColumnType::Date, None),
        ("f", ColumnType::Boolean, Some(FieldValue::Boolean(false))),
        ("2", ColumnType::Boolean, None),
    ] {
        assert_eq!(
            typed(text, column_type),
            value,
            "{text:?} as {column_type:?}"
        );
    }
}

#[test]
fn a_locale_decides_the_decimal_sign() {
    let value = convert("1234,5", Convert::KeepIdentifiers, &german());
    assert_eq!(value, number(1234.5, EntryFormat::General));
    assert_eq!(
        convert("1.234,5", Convert::KeepIdentifiers, &german()),
        number(1234.5, EntryFormat::GroupedDecimals)
    );
    for text in ["1.5", "3.14159"] {
        let value = convert(text, Convert::KeepIdentifiers, &german());
        assert_eq!(value, FieldValue::Text, "{text:?}");
    }
}
