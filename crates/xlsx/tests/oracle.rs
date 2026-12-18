//! The worksheet reader against the TypeScript reader it replaces.
//!
//! Goal: this crate accepts and refuses the worksheets the TypeScript reader
//! of `packages/xlsx` does, for the same kind of reason, and reads each row
//! and cell of an accepted one to the same typed value.
//!
//! Method: `fixtures/tree-oracle.txt` holds 1,500 generated worksheets, half
//! of them with departures from the format (prefixes, odd spacing, character
//! references, comments, `CDATA`, rich text, unknown children, broken or
//! repeated attributes, wrong or missing end tags, an early end), and what
//! the TypeScript reader made of each under seven sets of limits
//! (`fixtures/generate-tree-oracle.ts` wrote it). Every worksheet is read
//! here under the same limits and printed in the fixture's form. The few
//! places where this reader differs on purpose are rewritten in the expected
//! text by [`deliberate`], each with its reason.

use std::fmt::Write as _;

use sheetwrite_xlsx::{
    Cell, ErrorKind, FormulaKind, Limit, Limits, ProblemCode, Row, SheetEvent, SheetReader,
    SheetSource, Value,
};

const FIXTURE: &[u8] = include_bytes!("fixtures/tree-oracle.txt");
const PART: &str = "xl/worksheets/sheet1.xml";
/// The limit sets every worksheet is read under. The fixture writes the
/// outcome under the first, the defaults, and under each other set only
/// where it differs.
const LIMIT_SETS: [&str; 7] = [
    "default",
    "depth-4",
    "depth-5",
    "depth-6",
    "attributes-2",
    "text-9",
    "elements-14",
];
/// Readings that differ shown in full when the test fails; the rest are counted.
const SHOWN_MAX: usize = 3;

/// Reads the fixture block by block: a name and a byte count on one line, then that many bytes.
struct Blocks {
    rest: &'static [u8],
}

impl Blocks {
    /// The next line, without its line break.
    fn line(&mut self) -> Option<&'static str> {
        let end = self.rest.iter().position(|byte| *byte == b'\n')?;
        let (line, rest) = self.rest.split_at(end);
        self.rest = &rest[1..];
        std::str::from_utf8(line).ok()
    }

    /// The text of the next block, when the block is called `name`.
    #[expect(
        clippy::unwrap_used,
        reason = "a test helper: a damaged oracle file fails the test"
    )]
    fn block(&mut self, name: &str) -> Option<&'static str> {
        let unread = self.rest;
        let (written, length) = self.line()?.split_once(' ')?;
        if written != name {
            self.rest = unread;
            return None;
        }
        let (text, rest) = self.rest.split_at(length.parse().unwrap());
        self.rest = &rest[1..];
        std::str::from_utf8(text).ok()
    }
}

/// The limits a fixture name stands for: `depth-4` is the defaults with a depth of four.
#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test helper: a fixture name the oracle does not know fails the test"
)]
fn limits_named(name: &str) -> Limits {
    let mut limits = Limits::DEFAULT;
    let Some((limit, written)) = name.split_once('-') else {
        return limits;
    };
    let value: u32 = written.parse().unwrap();
    match limit {
        "depth" => limits.xml_depth_max = value,
        "attributes" => limits.xml_attributes_max = value,
        "text" => limits.xml_text_bytes_max = u64::from(value),
        "elements" => limits.xml_elements_max = u64::from(value),
        other => panic!("unknown limit set {other}"),
    }
    limits
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: writing to a `String` cannot fail"
)]
fn hex(text: &str) -> String {
    if text.is_empty() {
        return "-".to_owned();
    }
    text.bytes().fold(String::new(), |mut digits, byte| {
        write!(digits, "{byte:02x}").unwrap();
        digits
    })
}

fn record(number: u32) -> String {
    if number == 0 {
        "-".to_owned()
    } else {
        number.to_string()
    }
}

fn row_line(row: &Row) -> String {
    let height = row
        .height
        .filter(|height| row.custom_height && *height > 0.0)
        .map_or_else(
            || "-".to_owned(),
            |height| format!("{:x}", height.to_bits()),
        );
    format!(
        "row {} height={height} hidden={} collapsed={} outline={}",
        row.index,
        u8::from(row.hidden),
        u8::from(row.collapsed),
        row.outline_level
    )
}

/// The line of a cell, whose style is its own, else the one its row gives every cell, else 0.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: writing to a `String` cannot fail"
)]
fn cell_line(cell: &Cell<'_>, row: &Row) -> String {
    let row_style = row.style.filter(|_| row.custom_format);
    let style = cell.style.or(row_style).unwrap_or(0);
    let value = match cell.value {
        Value::Blank => "blank".to_owned(),
        Value::Number(number) => format!("number {:x}", number.to_bits()),
        Value::Boolean(boolean) => format!("boolean {}", u8::from(boolean)),
        Value::SharedString(index) => format!("shared {index}"),
        Value::InlineString(text) => format!("inline {}", hex(text)),
        Value::Text(text) => format!("text {}", hex(text)),
        Value::Error(text) => format!("error {}", hex(text)),
        Value::Date(text) => format!("date {}", hex(text)),
    };
    let mut line = format!(
        "cell {},{} style={style} cm={} vm={} {value}",
        cell.address.row,
        cell.address.column,
        record(cell.cell_metadata),
        record(cell.value_metadata)
    );
    if let Some(formula) = cell.formula {
        let (kind, group) = match formula.kind {
            FormulaKind::Normal => ("normal", None),
            FormulaKind::Array => ("array", None),
            FormulaKind::Shared(index) => ("shared", Some(index)),
            FormulaKind::DataTable => ("dataTable", None),
            FormulaKind::Unknown => ("unknown", None),
        };
        let shared = group.map_or_else(|| "-".to_owned(), |index| index.to_string());
        let area = formula
            .range
            .filter(|_| formula.kind == FormulaKind::Array)
            .map_or_else(
                || "-".to_owned(),
                |area| {
                    let (first, last) = (area.first, area.last);
                    format!(
                        "{},{},{},{}",
                        first.row, first.column, last.row, last.column
                    )
                },
            );
        write!(
            line,
            " formula={kind} si={shared} area={area} source={}",
            hex(formula.text)
        )
        .unwrap();
    }
    line
}

/// What this crate makes of `xml` under `limits`, in the fixture's form.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: writing to a `String` cannot fail"
)]
fn outcome(xml: &str, limits: &Limits) -> String {
    let mut reader = SheetReader::new(xml.as_bytes(), PART, limits);
    let mut lines = Vec::new();
    let mut dimension = None;
    let mut row = Row::plain(0);
    loop {
        let inline = match reader.next_event() {
            Ok(Some(SheetEvent::Dimension(range))) => {
                let (first, last) = (range.first, range.last);
                dimension = Some(format!(
                    "dimension {},{},{},{}",
                    first.row, first.column, last.row, last.column
                ));
                false
            }
            Ok(Some(SheetEvent::Row(read))) => {
                row = read;
                lines.push(row_line(&row));
                false
            }
            Ok(Some(SheetEvent::Cell(cell))) => {
                lines.push(cell_line(&cell, &row));
                matches!(cell.value, Value::InlineString(_))
            }
            Ok(None) => break,
            Err(error) => return refusal(error.kind()),
        };
        let problems = reader.take_problems();
        if let (true, Some(line)) = (inline, lines.last_mut()) {
            let met = |code| u8::from(problems.iter().any(|problem| problem.code == code));
            let rich = met(ProblemCode::RichTextFlattened);
            write!(
                line,
                " rich={rich} phonetic={}",
                met(ProblemCode::PhoneticTextDropped)
            )
            .unwrap();
        }
    }
    lines.splice(0..0, dimension);
    lines.join("\n")
}

/// The fixture's line for a refusal: the limit by its TypeScript name, else `invalid`.
fn refusal(kind: ErrorKind) -> String {
    let limit = match kind {
        ErrorKind::Limit(Limit::XmlDepth) => "maxXmlDepth",
        ErrorKind::Limit(Limit::XmlAttributes) => "maxXmlAttributesPerElement",
        ErrorKind::Limit(Limit::XmlTextBytes) => "maxXmlTextBytes",
        ErrorKind::Limit(Limit::XmlElements) => "maxXmlElements",
        ErrorKind::Limit(Limit::Rows) => "maxRowsPerSheet",
        ErrorKind::Limit(Limit::Columns) => "maxColumnsPerSheet",
        ErrorKind::Io(_)
        | ErrorKind::Zip(_)
        | ErrorKind::Xml(_)
        | ErrorKind::Format(_)
        | ErrorKind::Limit(_) => return "refused invalid".to_owned(),
    };
    format!("refused limit {limit}")
}

/// The text a hex field of the fixture spells.
fn unhex(field: &str) -> String {
    let bytes: Vec<u8> = field
        .as_bytes()
        .chunks(2)
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect();
    String::from_utf8(bytes).unwrap_or_default()
}

/// The expected text with this reader's deliberate differences applied:
///
/// - **`cm` and `vm`** name a record by its number, counted from 1. The
///   TypeScript reader keeps the attribute's text; this one keeps the number,
///   and text that is no such number names no record.
/// - **`si`** names a shared formula's group by a number. The TypeScript
///   reader groups by the attribute's text, whatever it is; this reader
///   refuses a group that is not a number, as Excel does.
/// - **`ref`** of a formula is not reported for a shared formula here: the
///   reader gives the range it could read, and the fixture's `ref=` only says
///   that the attribute was written.
fn deliberate(expected: &str) -> String {
    let mut lines = Vec::new();
    for line in expected.lines() {
        let mut fields = Vec::new();
        for field in line.split(' ') {
            match deliberate_field(field) {
                Field::Given(text) => fields.push(text),
                Field::Unreported => {}
                Field::Refused => return "refused invalid".to_owned(),
            }
        }
        lines.push(fields.join(" "));
    }
    lines.join("\n")
}

/// What this reader makes of one field of an expected line.
enum Field {
    /// The field as this reader gives it.
    Given(String),
    /// A field this reader does not report.
    Unreported,
    /// A field this reader refuses the worksheet for.
    Refused,
}

fn deliberate_field(field: &str) -> Field {
    match field.split_once('=') {
        Some((name @ ("cm" | "vm"), written)) => {
            let number = unhex(written).trim_ascii().parse().unwrap_or(0);
            Field::Given(format!("{name}={}", record(number)))
        }
        Some(("si", written)) if written != "-" => {
            let group = unhex(written).trim_ascii().parse::<u32>();
            group.map_or(Field::Refused, |number| {
                Field::Given(format!("si={number}"))
            })
        }
        Some(("ref", _)) => Field::Unreported,
        Some(_) | None => Field::Given(field.to_owned()),
    }
}

/// Every generated worksheet reads as the TypeScript reader read it, under every limit set.
#[test]
fn worksheets_read_as_the_reader_this_crate_replaces_read_them() {
    let mut blocks = Blocks { rest: FIXTURE };
    let mut compared = 0;
    let mut different = Vec::new();
    while let Some(case) = blocks.line() {
        let xml = blocks.block("xml").unwrap();
        let mut unlimited = "";
        for name in LIMIT_SETS {
            let written = blocks.block(name).unwrap_or(unlimited);
            if name == LIMIT_SETS[0] {
                unlimited = written;
            }
            let expected = deliberate(written);
            let read = outcome(xml, &limits_named(name));
            compared += 1;
            if read != expected {
                different.push(format!(
                    "{case} under {name}\n{xml}\n-- expected\n{expected}\n-- read\n{read}\n"
                ));
            }
        }
    }
    assert!(compared > 0, "the fixture holds no worksheet");
    let shown = different
        .iter()
        .take(SHOWN_MAX)
        .cloned()
        .collect::<String>();
    assert!(
        different.is_empty(),
        "{} of {compared} readings differ; the first:\n{shown}",
        different.len()
    );
}
