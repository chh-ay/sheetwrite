use sheetwrite_document::address::ColumnId;
use sheetwrite_document::address::ColumnName;
use sheetwrite_document::query::CsvSource;
use sheetwrite_document::query::Delimiter;
use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryColumns;
use sheetwrite_document::query::SourceId;

use super::parse;
use crate::column::Value;
use crate::limits::Limits;

/// Three text columns in a file with commas, without a header row and with its empty texts.
fn plain() -> CsvSource {
    let columns = ["a", "b", "c"].map(|name| QueryColumn {
        id: ColumnId::new(name).unwrap(),
        name: ColumnName::new(name).unwrap(),
        column_type: QueryColumnType::Text,
    });

    CsvSource {
        source_id: SourceId::new("s").unwrap(),
        locator: None,
        columns: QueryColumns::new(columns.to_vec()).unwrap(),
        delimiter: Delimiter::COMMA,
        has_no_header_row: true,
        keeps_empty_text: true,
    }
}

/// Written `|` between fields and `/` between rows, with `null` for null.
fn read(text: &str, source: &CsvSource) -> Result<String, String> {
    let batch = parse(text, source, &Limits::default()).map_err(|error| error.code)?;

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

#[test]
fn records_fill_the_declared_columns() {
    let with_header = CsvSource {
        has_no_header_row: false,
        ..plain()
    };
    let nulls = CsvSource {
        keeps_empty_text: false,
        ..plain()
    };
    let semicolons = CsvSource {
        delimiter: Delimiter::new(b';').unwrap(),
        ..plain()
    };

    for (text, source, expected) in [
        ("1,2,3\n4,5,6", &plain(), "1|2|3/4|5|6"),
        ("1\n4,5,6,7\n", &plain(), "1|null|null/4|5|6"),
        ("\n\r\n1,2,3\n\n\n4,5,6\n\n", &plain(), "1|2|3/4|5|6"),
        // A quoted empty text is a record; an empty line is none.
        ("\"\"\n\n1,,3", &plain(), "|null|null/1||3"),
        ("\"\"\n\n1,,3", &nulls, "null|null|null/1|null|3"),
        ("\"x\"\"y\";\"é\n;\";", &semicolons, "x\"y|é\n;|"),
        ("c,x,a,b\r3,0,1,2\r6,0,4", &with_header, "1|2|3/4|null|6"),
        ("\n\na,b,c\n1,2,3", &with_header, "1|2|3"),
        ("a,b,c", &with_header, ""),
        ("", &plain(), ""),
        // The first line isn't an instruction here, as when Excel opens a file.
        ("sep=;\n1,2,3", &plain(), "sep=;|null|null/1|2|3"),
    ] {
        assert_eq!(read(text, source).as_deref(), Ok(expected), "{text:?}");
    }
}

#[test]
fn malformed_text_and_headers_are_refused() {
    let with_header = CsvSource {
        has_no_header_row: false,
        ..plain()
    };
    for (text, source, code) in [
        ("\"open", &plain(), "csv"),
        ("\"a\"b,c", &plain(), "csv"),
        ("", &with_header, "column"),
        ("a,b", &with_header, "column"),
        ("a,b,c,b", &with_header, "duplicate-column"),
    ] {
        assert_eq!(read(text, source), Err(code.to_owned()), "{text:?}");
    }
}
