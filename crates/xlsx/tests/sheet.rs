//! The worksheet reader on hand-written parts: what each shape of cell
//! reads as, and that the result does not depend on how the input is cut.

use std::io::Read;

use sheetwrite_xlsx::{
    Cell, CellAddress, CellRange, ErrorKind, FormatFault, Formula, FormulaKind, Limit, Limits,
    Problem, ProblemCode, Result, Row, Severity, SheetEvent, SheetReader, SheetSource, Value,
    XmlFault,
};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Gives its bytes a few at a time, as a slow stream does.
struct Drip<'a> {
    bytes: &'a [u8],
    step: usize,
}

impl Read for Drip<'_> {
    fn read(&mut self, target: &mut [u8]) -> std::io::Result<usize> {
        let count = self.step.min(self.bytes.len()).min(target.len());
        let (head, rest) = self.bytes.split_at(count);
        target[..count].copy_from_slice(head);
        self.bytes = rest;
        Ok(count)
    }
}

fn worksheet(sheet_data: &str) -> String {
    format!("<worksheet xmlns=\"{MAIN}\"><sheetData>{sheet_data}</sheetData></worksheet>")
}

/// Reads `xml` in pieces of `step` bytes and gives each event to `visit`.
fn read(xml: &str, step: usize, mut visit: impl FnMut(SheetEvent<'_>)) -> Result<Vec<Problem>> {
    let input = Drip {
        bytes: xml.as_bytes(),
        step,
    };
    let mut reader = SheetReader::new(input, "xl/worksheets/sheet1.xml", &Limits::DEFAULT);
    while let Some(event) = reader.next_event()? {
        visit(event);
    }
    Ok(reader.take_problems())
}

/// Asserts that `xml` reads as exactly `expected` cells, however it is cut.
#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a read error fails the test"
)]
fn assert_cells(xml: &str, expected: &[Cell<'_>]) {
    for step in [1, 7, usize::MAX] {
        let mut next = 0;
        read(xml, step, |event| {
            if let SheetEvent::Cell(cell) = event {
                assert_eq!(Some(&cell), expected.get(next), "cell {next} of {xml}");
                next += 1;
            }
        })
        .unwrap();
        assert_eq!(next, expected.len(), "cells of {xml}");
    }
}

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

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a part that reads fails the test"
)]
fn failure(xml: &str) -> sheetwrite_xlsx::Error {
    read(xml, usize::MAX, |_| {}).unwrap_err()
}

/// How `xml` reads within `limits`: the limit it passes, if any. The answer
/// must not depend on how the input is cut.
#[expect(
    clippy::panic,
    reason = "a test helper: a failure that is not a limit fails the test"
)]
fn limit_passed(xml: &str, limits: &Limits) -> Option<Limit> {
    let passed = [1, 7, usize::MAX].map(|step| {
        let input = Drip {
            bytes: xml.as_bytes(),
            step,
        };
        let mut reader = SheetReader::new(input, "xl/worksheets/sheet1.xml", limits);
        let error = loop {
            match reader.next_event() {
                Ok(Some(_)) => {}
                Ok(None) => return None,
                Err(error) => break error,
            }
        };
        let ErrorKind::Limit(limit) = error.kind() else {
            panic!("{xml}: {error}");
        };
        Some(limit)
    });
    assert!(passed.iter().all(|limit| *limit == passed[0]), "{xml}");
    passed[0]
}

/// The limits on markup hold at their edge: a part exactly at a limit reads,
/// and the same part reads as over that limit once the limit is one lower.
/// Text counts in resolved UTF-8 bytes over every piece of an element, an
/// element without content does not count as a level, and the elements of a
/// row count only until the row ends.
#[test]
fn markup_limits_hold_at_their_edge() {
    type Lower = fn(&mut Limits, u32);
    let text: Lower = |limits, edge| limits.xml_text_bytes_max = u64::from(edge);
    let attributes: Lower = |limits, edge| limits.xml_attributes_max = edge;
    let depth: Lower = |limits, edge| limits.xml_depth_max = edge;
    let elements: Lower = |limits, edge| limits.xml_elements_max = u64::from(edge);
    let pieces = "a&amp;é<![CDATA[😀]]>b".repeat(10);
    let value = "é😀".repeat(15);
    let row = "<row><c><v>1</v></c><c><v>2</v></c></row>";
    let cases = [
        (
            worksheet(&format!(
                "<row><c t=\"inlineStr\"><is><t>{pieces}</t></is></c></row>"
            )),
            text,
            90,
            Limit::XmlTextBytes,
        ),
        (
            worksheet(&format!("<row><c unknown=\"{value}\"/></row>")),
            text,
            90,
            Limit::XmlTextBytes,
        ),
        (
            worksheet("<row r=\"1\" a=\"\" b=\"\" c=\"\"/>"),
            attributes,
            4,
            Limit::XmlAttributes,
        ),
        (
            worksheet("<row><c t=\"inlineStr\"><is><r><rPr><b/></rPr><t>x</t></r></is></c></row>"),
            depth,
            7,
            Limit::XmlDepth,
        ),
        (worksheet(&row.repeat(3)), elements, 7, Limit::XmlElements),
    ];
    for (xml, lower, edge, limit) in cases {
        let mut limits = Limits::DEFAULT;
        lower(&mut limits, edge);
        assert_eq!(limit_passed(&xml, &limits), None, "{xml}");
        lower(&mut limits, edge - 1);
        assert_eq!(limit_passed(&xml, &limits), Some(limit), "{xml}");
    }
}

/// The frame is the worksheet without its rows, byte for byte: what stands
/// before the first `sheetData`, that element left empty, and what stands
/// after it, however the input is cut and also when the rows fill several
/// windows of the reader. Comments, references and a second `sheetData` are
/// kept as written; a byte order mark is not; a reader that was not asked
/// keeps nothing.
#[test]
fn the_frame_is_the_worksheet_without_its_rows() {
    let head = format!(
        "<?xml version=\"1.0\"?>\n<x:worksheet xmlns:x=\"{MAIN}\"><x:sheetPr/>\
         <x:dimension ref=\"A1:B2\"/><!-- views --><x:cols><x:col min=\"1\" max=\"2\" width=\"9\"/></x:cols>"
    );
    let tail = "<x:mergeCells count=\"1\"><x:mergeCell ref=\"A1:B1\"/></x:mergeCells>\
                <x:hyperlinks><x:hyperlink ref=\"A2\" tooltip=\"a &amp; b\"/></x:hyperlinks>\
                <x:sheetData><x:row r=\"9\"/></x:sheetData><![CDATA[<]]></x:worksheet>\n";
    let row = "<x:row r=\"1\"><x:c r=\"A1\"><x:v>1</x:v></x:c><x:c r=\"B1\" t=\"str\"><x:v>text</x:v></x:c></x:row>";
    let many_rows = "<x:row><x:c><x:v>1</x:v></x:c></x:row>".repeat(5_000);
    let cases = [
        (
            format!("{head}<x:sheetData>{row}<!-- between --><x:other/></x:sheetData>{tail}"),
            format!("{head}<x:sheetData></x:sheetData>{tail}"),
        ),
        (
            format!("{head}<x:sheetData a = 'b' >{many_rows}</x:sheetData >{tail}"),
            format!("{head}<x:sheetData a = 'b' ></x:sheetData>{tail}"),
        ),
        (
            format!("\u{FEFF}{head}<x:sheetData />{tail}"),
            format!("{head}<x:sheetData />{tail}"),
        ),
        (
            format!("{head}</x:worksheet>"),
            format!("{head}</x:worksheet>"),
        ),
    ];
    for (xml, frame) in cases {
        for step in [1, 7, usize::MAX] {
            let input = Drip {
                bytes: xml.as_bytes(),
                step,
            };
            let mut reader =
                SheetReader::new(input, "xl/worksheets/sheet1.xml", &Limits::DEFAULT).keep_frame();
            while reader.next_event().unwrap().is_some() {}
            let kept = String::from_utf8(reader.take_frame()).unwrap();
            assert_eq!(kept, frame, "in steps of {step}");
            assert!(reader.take_frame().is_empty());
        }
        let input = Drip {
            bytes: xml.as_bytes(),
            step: usize::MAX,
        };
        let mut reader = SheetReader::new(input, "xl/worksheets/sheet1.xml", &Limits::DEFAULT);
        while reader.next_event().unwrap().is_some() {}
        assert!(reader.take_frame().is_empty());
    }
}

/// Each cell type reads as its value: numbers in every spelling Excel and
/// other writers use, booleans, shared string indexes, inline and rich text,
/// formula strings, errors and ISO dates.
#[test]
fn each_cell_type_reads_as_its_value() {
    let xml = worksheet(concat!(
        r#"<row r="1"><c r="A1"><v>42</v></c><c r="B1" t="n"><v>-1.5E-3</v></c>"#,
        r#"<c r="C1" t="b"><v>1</v></c><c r="D1" t="s"><v>7</v></c>"#,
        r#"<c r="E1" t="inlineStr"><is><t>a &lt;b&gt; &amp; &#x63;</t></is></c>"#,
        r#"<c r="F1" t="inlineStr"><is><r><rPr><b/></rPr><t>ri</t></r><r><t>ch</t></r></is></c>"#,
        r#"<c r="G1" t="str"><v>tab_x0009_end</v></c><c r="H1" t="e"><v>#N/A</v></c>"#,
        r#"<c r="I1" t="d"><v>2024-02-29T12:00:00</v></c><c r="J1" s="3"/>"#,
        "<c r=\"K1\" t=\"str\"><v>a\r\nb\rc&amp;\r\nd_x000D_&#13;e</v></c></row>",
    ));
    let styled = Cell {
        style: Some(3),
        ..cell(0, 9, Value::Blank)
    };
    assert_cells(
        &xml,
        &[
            cell(0, 0, Value::Number(42.0)),
            cell(0, 1, Value::Number(-0.0015)),
            cell(0, 2, Value::Boolean(true)),
            cell(0, 3, Value::SharedString(7)),
            cell(0, 4, Value::InlineString("a <b> & c")),
            cell(0, 5, Value::InlineString("rich")),
            cell(0, 6, Value::Text("tab\tend")),
            cell(0, 7, Value::Error("#N/A")),
            cell(0, 8, Value::Date("2024-02-29T12:00:00")),
            styled,
            cell(0, 10, Value::Text("a\nb\nc&\nd\r\re")),
        ],
    );
}

/// A formula keeps its text, its kind and the range it covers: a plain
/// formula with its saved result, an array formula, the first cell of a
/// shared formula and a cell that takes it.
#[test]
fn formulas_read_with_kind_and_range() {
    let xml = worksheet(concat!(
        r#"<row r="2"><c r="A2"><f>A1&amp;"x"</f><v>3</v></c>"#,
        r#"<c r="B2" cm="1"><f t="array" ref="B2:B4">SEQUENCE(3)</f><v>1</v></c>"#,
        r#"<c r="C2"><f t="shared" ref="C2:C3" si="0">A2*2</f><v>6</v></c></row>"#,
        r#"<row r="3"><c r="C3"><f t="shared" si="0"/><v>8</v></c></row>"#,
    ));
    let range = |first_row, last_row, column| {
        Some(CellRange {
            first: CellAddress {
                row: first_row,
                column,
            },
            last: CellAddress {
                row: last_row,
                column,
            },
        })
    };
    let with = |text, kind, range, base: Cell<'static>| Cell {
        formula: Some(Formula {
            text,
            kind,
            range,
            always: false,
        }),
        ..base
    };
    let array = Cell {
        cell_metadata: 1,
        ..cell(1, 1, Value::Number(1.0))
    };
    assert_cells(
        &xml,
        &[
            with(
                "A1&\"x\"",
                FormulaKind::Normal,
                None,
                cell(1, 0, Value::Number(3.0)),
            ),
            with("SEQUENCE(3)", FormulaKind::Array, range(1, 3, 1), array),
            with(
                "A2*2",
                FormulaKind::Shared(0),
                range(1, 2, 2),
                cell(1, 2, Value::Number(6.0)),
            ),
            with(
                "",
                FormulaKind::Shared(0),
                None,
                cell(2, 2, Value::Number(8.0)),
            ),
        ],
    );
}

/// Files other writers produce read the same as Excel's: prefixed element
/// names, rows and cells without `r`, comments and `CDATA` inside a value,
/// a byte order mark, and content the reader does not model around the cells.
#[test]
fn unusual_but_valid_markup_reads_the_same() {
    let xml = format!(
        concat!(
            "\u{feff}<?xml version=\"1.0\"?><x:worksheet xmlns:x=\"{}\"><x:cols><x:col min=\"1\"/>",
            "</x:cols><x:sheetData><x:row><x:c><x:v>1<!-- one -->2</x:v></x:c>",
            "<x:c t=\"str\"><x:v><![CDATA[<raw>]]></x:v></x:c><x:c><x:extLst><x:v>9</x:v>",
            "</x:extLst></x:c></x:row><x:row><x:c t='b'><x:v>0</x:v></x:c></x:row>",
            "</x:sheetData><x:mergeCells/></x:worksheet>\n"
        ),
        MAIN
    );
    assert_cells(
        &xml,
        &[
            cell(0, 0, Value::Number(12.0)),
            cell(0, 1, Value::Text("<raw>")),
            cell(0, 2, Value::Blank),
            cell(1, 0, Value::Boolean(false)),
        ],
    );
}

/// A row reports the attributes Excel keeps on it, before its cells, and the
/// sheet's declared range is reported before the first row.
#[test]
fn rows_and_the_dimension_are_reported() {
    let rows_xml = concat!(
        r#"<row r="5" s="2" customFormat="1" ht="30.5" customHeight="1" hidden="true" "#,
        r#"outlineLevel="2" collapsed="1"><c r="A5"/></row><row r="9"/>"#,
    );
    let xml = format!(
        "<worksheet xmlns=\"{MAIN}\"><dimension ref=\"A5:A9\"/><sheetData>{rows_xml}</sheetData></worksheet>"
    );
    let mut rows = Vec::new();
    let mut dimensions = Vec::new();
    read(&xml, usize::MAX, |event| match event {
        SheetEvent::Dimension(range) => dimensions.push((range, rows.len())),
        SheetEvent::Row(row) => rows.push(row),
        SheetEvent::Cell(_) => {}
    })
    .unwrap();
    let declared = CellRange {
        first: CellAddress { row: 4, column: 0 },
        last: CellAddress { row: 8, column: 0 },
    };
    assert_eq!(dimensions, [(declared, 0)]);
    let styled = Row {
        index: 4,
        style: Some(2),
        height: Some(30.5),
        custom_height: true,
        custom_format: true,
        hidden: true,
        collapsed: true,
        outline_level: 2,
    };
    assert_eq!(rows, [styled, Row::plain(8)]);
}

/// The declared range is only a hint: a sheet without one, and a sheet whose
/// range is smaller than its cells, both report every cell, so a store that
/// sized itself from the hint must grow instead of dropping cells.
#[test]
fn a_missing_or_too_small_dimension_loses_no_cell() {
    let rows_xml = concat!(
        r#"<row r="1"><c r="A1"><v>1</v></c></row>"#,
        r#"<row r="40"><c r="Z40"><v>2</v></c></row>"#,
    );
    let last = CellAddress {
        row: 39,
        column: 25,
    };
    for (declared, expected) in [
        ("", None),
        (
            r#"<dimension ref="A1"/>"#,
            Some(CellRange {
                first: CellAddress { row: 0, column: 0 },
                last: CellAddress { row: 0, column: 0 },
            }),
        ),
    ] {
        let xml = format!(
            "<worksheet xmlns=\"{MAIN}\">{declared}<sheetData>{rows_xml}</sheetData></worksheet>"
        );
        let mut hint = None;
        let mut addresses = Vec::new();
        read(&xml, usize::MAX, |event| match event {
            SheetEvent::Dimension(range) => hint = Some(range),
            SheetEvent::Row(_) => {}
            SheetEvent::Cell(cell) => addresses.push(cell.address),
        })
        .unwrap();
        assert_eq!(hint, expected, "{xml}");
        assert_eq!(
            addresses,
            [CellAddress { row: 0, column: 0 }, last],
            "{xml}"
        );
    }
}

/// Rich text and phonetic guides are read as plain text and reported as
/// problems at their cell; a plain sheet reports none.
#[test]
fn flattened_text_is_reported_as_a_problem() {
    let xml = worksheet(concat!(
        r#"<row r="1"><c r="B1" t="inlineStr"><is><r><t>a</t></r><rPh sb="0" eb="1"><t>x</t>"#,
        r#"</rPh></is></c><c r="C1" t="inlineStr"><is><t>plain</t></is></c></row>"#,
    ));
    let problems = read(&xml, usize::MAX, |_| {}).unwrap();
    let at = Some(CellAddress { row: 0, column: 1 });
    let codes: Vec<_> = problems
        .iter()
        .map(|problem| (problem.code, problem.cell))
        .collect();
    assert_eq!(
        codes,
        [
            (ProblemCode::RichTextFlattened, at),
            (ProblemCode::PhoneticTextDropped, at)
        ]
    );
    assert!(
        problems.iter().all(|problem| problem.code.lossy()),
        "both lose formatting"
    );
    // Flattened runs change what the cell shows; a dropped guide does not.
    let shown = problems.iter().map(|problem| problem.code.excel_differs());
    assert_eq!(shown.collect::<Vec<_>>(), [true, false]);
    let severities = problems.iter().map(|problem| problem.code.severity());
    assert_eq!(
        severities.collect::<Vec<_>>(),
        [Severity::Warning, Severity::Info]
    );
    let described = |code: ProblemCode| [code.code(), code.message(), code.hint()];
    let mut texts = problems.iter().flat_map(|problem| described(problem.code));
    assert!(
        texts.all(|text| !text.is_empty()),
        "a problem has a code, a message and a hint"
    );
}

/// A part that is not well-formed, or breaks a rule of the format, stops
/// with an error that names the fault, the part and the byte, and whose text
/// carries its stable code, the part and what to do; it never panics.
#[test]
fn malformed_parts_stop_with_a_located_error() {
    let cases = [
        (
            worksheet("<row><c><v>1</v></row>"),
            ErrorKind::Xml(XmlFault::Mismatch),
        ),
        (
            worksheet("<row><c><v>1</v></c>"),
            ErrorKind::Xml(XmlFault::Mismatch),
        ),
        (
            worksheet("<row><c t=\"str\"><v>&nbsp;</v></c></row>"),
            ErrorKind::Xml(XmlFault::Entity),
        ),
        (
            worksheet("<row><c r=\"A1\" s=1/></row>"),
            ErrorKind::Xml(XmlFault::Syntax),
        ),
        (
            "<worksheet><sheetData/></worksheet>".to_owned(),
            ErrorKind::Format(FormatFault::Root),
        ),
        (
            format!("<sst xmlns=\"{MAIN}\"/>"),
            ErrorKind::Format(FormatFault::Root),
        ),
        (
            format!("<worksheet xmlns=\"{MAIN}\"><sheetData>"),
            ErrorKind::Xml(XmlFault::Truncated),
        ),
        (
            worksheet("<row r=\"2\"><c r=\"A1\"/></row>"),
            ErrorKind::Format(FormatFault::CellOutsideRow),
        ),
        (
            worksheet("<row><c><v>1e999</v></c></row>"),
            ErrorKind::Format(FormatFault::Number),
        ),
        (
            worksheet("<row><c t=\"s\"><v>-1</v></c></row>"),
            ErrorKind::Format(FormatFault::SharedStringIndex),
        ),
        (
            worksheet("<row r=\"1048577\"/>"),
            ErrorKind::Limit(Limit::Rows),
        ),
        (
            worksheet("<row><c r=\"XFE1\"/></row>"),
            ErrorKind::Limit(Limit::Columns),
        ),
    ];
    for (xml, kind) in cases {
        let error = failure(&xml);
        assert_eq!(error.kind(), kind, "{xml}");
        assert_eq!(error.part(), Some("xl/worksheets/sheet1.xml"), "{xml}");
        let length = u64::try_from(xml.len()).unwrap();
        assert!(
            error.offset().is_some_and(|offset| offset <= length),
            "{xml}"
        );
        let text = error.to_string();
        let envelope = [error.code(), "xl/worksheets/sheet1.xml", error.hint()];
        assert!(
            envelope
                .iter()
                .all(|piece| !piece.is_empty() && text.contains(piece)),
            "{text}"
        );
    }
}
