//! The repository's workbook fixtures through the reader and the writer.

use std::path::{Path, PathBuf};

use sheetwrite_xlsx::{
    copy_workbook, CellAddress, CellRange, ErrorKind, Formula, FormulaKind, Limit, Limits, Row,
    SharedStrings, SheetEvent, SheetSource, Value, WorkbookReader, WriteOptions, XmlFault,
    ZipFault,
};

/// A cell with its text owned and its shared string resolved, so that two
/// files with different string tables compare equal when they show the same.
#[derive(Debug, Clone, PartialEq)]
enum Read {
    Dimension(CellRange),
    Row(Row),
    Cell {
        address: CellAddress,
        style: Option<u32>,
        value: String,
        formula: Option<(String, FormulaKind)>,
    },
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every workbook fixture that a spreadsheet application or Sheetwrite wrote.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: an unreadable fixture folder fails the test"
)]
fn workbooks() -> Vec<PathBuf> {
    let folders = [
        "packages/xlsx/test/fixtures",
        "test/fixtures/excel-checks",
        "bench/fixtures",
    ];
    let hostile = [
        "compression-ratio.xlsx",
        "corrupt-deflate.xlsx",
        "deep-xml.xlsx",
        "doctype.xlsx",
        "traversal.xlsx",
    ];
    let mut paths = Vec::new();
    for folder in folders {
        for entry in std::fs::read_dir(repository().join(folder)).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            let workbook = name.ends_with(".xlsx") || name.ends_with(".xlsm");
            if workbook && !hostile.contains(&name.as_str()) {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
}

/// Everything the reader reports of a workbook.
#[derive(Debug, PartialEq)]
struct Contents {
    /// The workbook part, the styles and what each worksheet says besides
    /// its rows, as `Debug` spells them.
    records: String,
    sheets: Vec<Vec<Read>>,
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a string index outside the table fails the test"
)]
fn owned(event: SheetEvent<'_>, strings: &SharedStrings) -> Read {
    let cell = match event {
        SheetEvent::Dimension(range) => return Read::Dimension(range),
        SheetEvent::Row(row) => return Read::Row(row),
        SheetEvent::Cell(cell) => cell,
    };
    let value = if let Value::SharedString(index) = cell.value {
        format!("string {:?}", strings.get(index).unwrap())
    } else {
        format!("{:?}", cell.value)
    };
    let formula = cell.formula;
    Read::Cell {
        address: cell.address,
        style: cell.style,
        value,
        formula: formula.map(|Formula { text, kind, .. }| (text.to_owned(), kind)),
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a read error fails the test"
)]
fn read_all(bytes: &[u8]) -> Contents {
    let mut reader = WorkbookReader::open(bytes, Limits::DEFAULT).unwrap();
    let strings = reader.shared_strings().unwrap();
    let workbook = reader.workbook().clone();
    let mut records = format!("{workbook:?} {:?}", reader.styles().unwrap());
    let mut sheets = Vec::new();
    for index in 0..u32::try_from(workbook.sheets.len()).unwrap() {
        let mut events = Vec::new();
        if let Some(mut sheet) = reader.sheet(index).unwrap() {
            while let Some(event) = sheet.next_event().unwrap() {
                events.push(owned(event, &strings));
            }
            records.push_str(&format!(" {:?}", sheet.worksheet()));
        }
        sheets.push(events);
    }
    Contents { records, sheets }
}

/// A workbook that is read, written and read again shows the same sheets,
/// names, styles, columns, rows, cells, values and formulas: nothing the reader reports is
/// lost or changed by the writer. Runs over every fixture in the repository.
#[test]
fn every_fixture_reads_the_same_after_a_round_trip() {
    let paths = workbooks();
    assert!(paths.len() > 20, "the fixture folders moved");
    for path in paths {
        let original = std::fs::read(&path).unwrap();
        let before = read_all(&original);
        let mut reader = WorkbookReader::open(original.as_slice(), Limits::DEFAULT).unwrap();
        let written = copy_workbook(&mut reader, Vec::new(), &WriteOptions::DEFAULT).unwrap();
        let after = read_all(&written);
        assert_eq!(before, after, "{}", path.display());
    }
}

/// Each hostile fixture stops with the error that names its attack, and
/// never panics: an expansion past the limits, a flipped bit in a deflate
/// stream (which still inflates, to bytes the CRC-32 refuses), XML nested
/// too deep, a document type declaration and a part name that leaves the package.
#[test]
fn hostile_fixtures_are_refused() {
    let read = |name: &str, limits: Limits| {
        let path = repository().join("packages/xlsx/test/fixtures").join(name);
        let bytes = std::fs::read(path).unwrap();
        let outcome = WorkbookReader::open(bytes.as_slice(), limits).and_then(|mut reader| {
            reader.shared_strings()?;
            let mut sheet = reader.sheet(0)?.unwrap();
            while sheet.next_event()?.is_some() {}
            Ok(())
        });
        outcome.unwrap_err().kind()
    };
    let shallow = Limits {
        xml_depth_max: 8,
        ..Limits::DEFAULT
    };
    let tight = Limits {
        compression_ratio_max: 2.0,
        ..Limits::DEFAULT
    };
    assert_eq!(
        read("compression-ratio.xlsx", tight),
        ErrorKind::Limit(Limit::CompressionRatio)
    );
    assert_eq!(
        read("corrupt-deflate.xlsx", Limits::DEFAULT),
        ErrorKind::Zip(ZipFault::Checksum)
    );
    assert_eq!(
        read("deep-xml.xlsx", shallow),
        ErrorKind::Limit(Limit::XmlDepth)
    );
    assert_eq!(
        read("doctype.xlsx", Limits::DEFAULT),
        ErrorKind::Xml(XmlFault::Doctype)
    );
    assert_eq!(
        read("traversal.xlsx", Limits::DEFAULT),
        ErrorKind::Zip(ZipFault::Name)
    );
}
