use super::{parse, CsvOptions};
use crate::column::Value;
use crate::plan::{ColumnSpec, ColumnType, Limits};

const NAMES: [&str; 3] = ["a", "b", "c"];

/// Three text columns, written `|` between fields and `/` between rows, with
/// `null` for null.
fn read(bytes: &[u8], options: CsvOptions) -> Result<String, String> {
    let columns = NAMES.map(|name| ColumnSpec {
        id: name.to_owned(),
        name: name.to_owned(),
        column_type: ColumnType::Text,
    });
    let batch = parse(bytes, &columns, options, &Limits::default()).map_err(|error| error.code)?;

    let cell = |row, column| {
        let value = batch.value(column, row).unwrap();
        if let Value::Text(text) = value {
            return text.to_owned();
        }

        assert_eq!(
            value,
            Value::Null,
            "a text column holds only texts and nulls"
        );
        "null".to_owned()
    };
    let row = |row| [0, 1, 2].map(|column| cell(row, column)).join("|");
    Ok((0..batch.rows).map(row).collect::<Vec<_>>().join("/"))
}

const PLAIN: CsvOptions = CsvOptions {
    delimiter: b',',
    headers: false,
    empty_is_null: false,
};

#[test]
fn records_fill_the_declared_columns() {
    let with_header = CsvOptions {
        headers: true,
        ..PLAIN
    };
    let nulls = CsvOptions {
        empty_is_null: true,
        ..PLAIN
    };
    let semicolons = CsvOptions {
        delimiter: b';',
        ..PLAIN
    };

    for (text, options, expected) in [
        ("1,2,3\n4,5,6", PLAIN, "1|2|3/4|5|6"),
        ("1\n4,5,6,7\n", PLAIN, "1|null|null/4|5|6"),
        ("\n\r\n1,2,3\n\n\n4,5,6\n\n", PLAIN, "1|2|3/4|5|6"),
        // A quoted empty text is a record; an empty line is none.
        ("\"\"\n\n1,,3", PLAIN, "|null|null/1||3"),
        ("\"\"\n\n1,,3", nulls, "null|null|null/1|null|3"),
        ("\"x\"\"y\";\"é\n;\";", semicolons, "x\"y|é\n;|"),
        ("c,x,a,b\r3,0,1,2\r6,0,4", with_header, "1|2|3/4|null|6"),
        ("\n\na,b,c\n1,2,3", with_header, "1|2|3"),
        ("a,b,c", with_header, ""),
        ("", PLAIN, ""),
        // The first line isn't an instruction here, as when Excel opens a file.
        ("sep=;\n1,2,3", PLAIN, "sep=;|null|null/1|2|3"),
    ] {
        assert_eq!(
            read(text.as_bytes(), options).as_deref(),
            Ok(expected),
            "{text:?}"
        );

        let marked = [b"\xEF\xBB\xBF", text.as_bytes()].concat();
        assert_eq!(read(&marked, options).as_deref(), Ok(expected), "{text:?}");
    }

    let utf16: Vec<u8> = "\u{feff}1,é,3"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(read(&utf16, PLAIN).as_deref(), Ok("1|é|3"));
}

#[test]
fn malformed_text_and_headers_are_refused() {
    let with_header = CsvOptions {
        headers: true,
        ..PLAIN
    };
    for (bytes, options, code) in [
        (&b"\"open"[..], PLAIN, "csv"),
        (b"\"a\"b,c", PLAIN, "csv"),
        (b"1,\xff", PLAIN, "csv"),
        (b"", with_header, "column"),
        (b"a,b", with_header, "column"),
        (b"a,b,c,b", with_header, "duplicate-column"),
    ] {
        assert_eq!(read(bytes, options), Err(code.to_owned()), "{bytes:?}");
    }

    for delimiter in [b'"', b'\n', b'\r', 0, 0xc3] {
        let options = CsvOptions { delimiter, ..PLAIN };
        assert_eq!(read(b"a", options), Err("csv-options".to_owned()));
    }
}
