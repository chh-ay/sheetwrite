//! The writer through the reader: what is written reads back as it was given.

use std::io::Cursor;

use sheetwrite_xlsx::{
    Cell, CellAddress, CellRange, DefinedName, ErrorKind, ExternalBook, ExternalCell,
    ExternalSheet, ExternalValue, FormatFault, Formula, FormulaKind, Limits, Namespaces, Row,
    Seekable, SheetEvent, SheetInfo, SheetSink, SheetSource, StringTable, Value, Visibility,
    WorkbookProperties, WorkbookReader, WorkbookWriter, WriteOptions,
};

const fn cell(row: u32, column: u32, value: Value<'_>) -> Cell<'_> {
    Cell {
        address: CellAddress { row, column },
        style: None,
        value,
        formula: None,
        cell_metadata: 0,
        value_metadata: 0,
    }
}

fn sheet(name: &str, visibility: Visibility) -> SheetInfo {
    SheetInfo {
        name: name.to_owned(),
        visibility,
    }
}

/// Writes one sheet holding `events` and returns the package.
fn write(events: &[SheetEvent<'_>]) -> sheetwrite_xlsx::Result<Vec<u8>> {
    let mut writer = WorkbookWriter::new(Vec::new(), &WriteOptions::DEFAULT);
    let mut sink = writer.sheet(sheet("Data", Visibility::Visible))?;
    for event in events {
        sink.event(event)?;
    }
    sink.finish()?;
    writer.finish()
}

/// Asserts that the first sheet of `package` reads as exactly `expected`.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a read error fails the test"
)]
fn assert_reads(package: &[u8], expected: &[SheetEvent<'_>]) {
    let mut reader = WorkbookReader::open(package, Limits::DEFAULT).unwrap();
    let mut source = reader.sheet(0).unwrap().unwrap();
    let mut next = 0;
    while let Some(event) = source.next_event().unwrap() {
        assert_eq!(Some(&event), expected.get(next), "event {next}");
        next += 1;
    }
    assert_eq!(next, expected.len(), "events of the sheet");
}

/// Every kind of value, with the text and numbers that are hardest to write,
/// reads back as it was written: markup characters, characters XML cannot
/// hold, text that looks like an escape, and numbers at the edges of `f64`.
#[test]
fn every_value_reads_back_as_written() {
    let range = CellRange {
        first: CellAddress { row: 2, column: 0 },
        last: CellAddress { row: 3, column: 1 },
    };
    let formula = |text, kind, range| {
        Some(Formula {
            text,
            kind,
            range,
            always: kind == FormulaKind::Array,
        })
    };
    let numbers = [
        0.1,
        -2.5,
        1e21,
        1.5e-7,
        f64::MAX,
        5e-324,
        123_456_789_012_345_680.0,
        -0.0,
    ];
    let mut events = vec![
        SheetEvent::Dimension(CellRange {
            first: CellAddress { row: 0, column: 0 },
            last: CellAddress {
                row: 1_048_575,
                column: 16_383,
            },
        }),
        SheetEvent::Row(Row {
            height: Some(22.5),
            custom_height: true,
            hidden: true,
            ..Row::plain(0)
        }),
        SheetEvent::Cell(cell(
            0,
            0,
            Value::InlineString(" <a> & \"b\" \u{1}_x0041_ \u{1f600} \r\n "),
        )),
        SheetEvent::Cell(cell(0, 1, Value::Boolean(false))),
        SheetEvent::Cell(cell(0, 16_383, Value::Error("#DIV/0!"))),
        SheetEvent::Row(Row::plain(2)),
        SheetEvent::Cell(Cell {
            formula: formula("SEQUENCE(2,2)&\"<\"", FormulaKind::Array, Some(range)),
            style: Some(0),
            cell_metadata: 1,
            ..cell(2, 0, Value::Text("1<"))
        }),
        SheetEvent::Cell(Cell {
            formula: formula("A1", FormulaKind::Shared(4), Some(range)),
            ..cell(2, 1, Value::Blank)
        }),
        SheetEvent::Cell(Cell {
            formula: formula("", FormulaKind::Shared(4), None),
            value_metadata: 2,
            ..cell(2, 2, Value::Date("2024-02-29"))
        }),
        SheetEvent::Row(Row::plain(1_048_575)),
    ];
    for (column, number) in (0..).zip(numbers) {
        events.push(SheetEvent::Cell(cell(
            1_048_575,
            column,
            Value::Number(number),
        )));
    }
    assert_reads(&write(&events).unwrap(), &events);
}

/// The workbook part keeps the sheets' names and visibility, the defined
/// names and the date system, and a string table built by interning gives
/// equal strings one index. The package is read through a seekable file.
#[test]
fn workbook_parts_read_back_as_written() {
    let mut table = StringTable::default();
    let indexes = ["x", "y & z", "x"].map(|text| table.intern(text));
    assert_eq!(indexes, [0, 1, 0]);

    let names = [
        DefinedName {
            name: Some("Rates".to_owned()),
            comment: Some("first\nsecond\t\"third\"".to_owned()),
            formula: "'Q&A'!$A$1:$B$2".to_owned(),
            ..DefinedName::default()
        },
        DefinedName {
            name: Some("_xlnm.Print_Area".to_owned()),
            formula: "Hidden!$A$1".to_owned(),
            sheet: Some(1),
            hidden: Some(true),
            ..DefinedName::default()
        },
    ];
    let sheets = [
        sheet("Q&A", Visibility::Visible),
        sheet("Hidden", Visibility::Hidden),
        sheet("Deep", Visibility::VeryHidden),
    ];
    let mut writer = WorkbookWriter::new(Vec::new(), &WriteOptions::DEFAULT);
    for info in &sheets {
        let mut sink = writer.sheet(info.clone()).unwrap();
        let shared = cell(0, 0, Value::SharedString(indexes[1]));
        sink.event(&SheetEvent::Cell(shared)).unwrap();
        sink.finish().unwrap();
    }
    writer.shared_strings(table.strings()).unwrap();
    for name in &names {
        writer.defined_name(name.clone());
    }
    let properties = WorkbookProperties {
        date_1904: Some(true),
        ..WorkbookProperties::default()
    };
    writer.properties(Namespaces::default(), Some(properties));
    let links = linked_books();
    for book in &links {
        writer.external_link(book).unwrap();
    }
    let package = writer.finish().unwrap();

    let file = Seekable::new(Cursor::new(package)).unwrap();
    let mut reader = WorkbookReader::open(file, Limits::DEFAULT).unwrap();
    let read = reader.workbook();
    assert_eq!(read.sheets, sheets);
    assert_eq!(format!("{:?}", read.defined_names), format!("{names:?}"));
    assert!(read.date_1904());
    let strings = reader.shared_strings().unwrap();
    assert_eq!(
        [strings.get(0), strings.get(1), strings.get(2)],
        [Some("x"), Some("y & z"), None]
    );
    let read: Vec<ExternalBook> = reader
        .external_links()
        .unwrap()
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(read, links);
    assert_eq!(read[1].file_name(), "Q&A 2024.xlsx");
}

/// Two linked books: one with saved values of every kind on its second
/// sheet, one known only by name, in a folder and with an escaped space.
fn linked_books() -> [ExternalBook; 2] {
    let at = |row, column| CellAddress { row, column };
    let values = [
        (at(0, 0), ExternalValue::Number(1.5)),
        (at(0, 2), ExternalValue::Boolean(true)),
        (at(4, 1), ExternalValue::Text("a & <b>\nc".to_owned())),
        (at(4, 3), ExternalValue::Error("#N/A".to_owned())),
    ];
    let saved = ExternalSheet {
        name: "Annual".to_owned(),
        cells: values
            .into_iter()
            .map(|(address, value)| ExternalCell { address, value })
            .collect(),
    };
    let empty = ExternalSheet {
        name: "Notes".to_owned(),
        cells: Vec::new(),
    };
    [
        ExternalBook {
            target: "Budget.xlsx".to_owned(),
            sheets: vec![empty.clone(), saved],
        },
        ExternalBook {
            target: "file:///C:\\Reports\\Q&A%202024.xlsx".to_owned(),
            sheets: vec![empty],
        },
    ]
}

/// A writer refuses what it cannot write as a valid sheet: a row or a cell
/// before the one written last, and a number that is not finite.
#[test]
fn invalid_input_is_refused() {
    let backwards_row = [
        SheetEvent::Row(Row::plain(3)),
        SheetEvent::Row(Row::plain(3)),
    ];
    let backwards_cell = [
        SheetEvent::Cell(cell(0, 2, Value::Blank)),
        SheetEvent::Cell(cell(0, 2, Value::Blank)),
    ];
    let cell_above = [
        SheetEvent::Cell(cell(5, 0, Value::Blank)),
        SheetEvent::Cell(cell(4, 0, Value::Blank)),
    ];
    for events in [&backwards_row[..], &backwards_cell, &cell_above] {
        let kind = write(events).unwrap_err().kind();
        assert_eq!(kind, ErrorKind::Format(FormatFault::Order));
    }
    for number in [f64::NAN, f64::INFINITY] {
        let kind = write(&[SheetEvent::Cell(cell(0, 0, Value::Number(number)))])
            .unwrap_err()
            .kind();
        assert_eq!(kind, ErrorKind::Format(FormatFault::Number));
    }
}
