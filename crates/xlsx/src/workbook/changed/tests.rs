use std::io::Cursor;

use sheetwrite_base::{Area, CellError, CellPos};

use crate::address::{parse_area, parse_cell};
use crate::error::Result;
use crate::workbook_tests::{write_styled_workbook, ONE_SHEET};
use crate::{
    CellChange, ChangeFault, ErrorKind, Limits, NewContent, PackageReader, PackageWriter,
    SheetChanges, Target, WorkbookReader, WrittenValue,
};

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STYLES: &str = "<cellXfs><xf/><xf/><xf/><xf/></cellXfs>";
const SHEET_PART: &str = "xl/sheet.xml";

fn cell(address: &str) -> CellPos {
    parse_cell(address.as_bytes()).unwrap()
}

fn area(address: &str) -> Area {
    parse_area(address.as_bytes()).unwrap()
}

fn number(address: &str, number: f64) -> CellChange<'static> {
    CellChange {
        at: cell(address),
        content: NewContent::Value(WrittenValue::Number(number)),
    }
}

fn part_text(file: &[u8], name: &str) -> String {
    let mut package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
    package.text(name).unwrap()
}

fn change_file(file: &[u8], changes: &[CellChange<'_>]) -> Result<Vec<u8>> {
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default())?;
    let on_first_sheet = SheetChanges {
        sheet: 0,
        cells: changes,
    };
    let say_move = |formula: &str, from: CellPos, to: CellPos| {
        format!("{formula} moved {} down", to.row.index() - from.row.index())
    };
    workbook.write_changed(&[on_first_sheet], say_move, Vec::new())
}

/// Changes the sheet with this content, and gives its new content.
fn change_sheet(content: &str, changes: &[CellChange<'_>]) -> Result<String> {
    let file = write_styled_workbook(ONE_SHEET, "<si><t>x</t></si>", STYLES, content);
    let changed = part_text(&change_file(&file, changes)?, SHEET_PART);
    let start = changed.find('>').unwrap() + 1;
    let end = changed.rfind("</worksheet>").unwrap();
    Ok(changed[start..end].to_owned())
}

fn change_rows(rows: &str, changes: &[CellChange<'_>]) -> String {
    let content = change_sheet(&format!("<sheetData>{rows}</sheetData>"), changes).unwrap();
    let inside = content.strip_prefix("<sheetData>").unwrap();
    inside.strip_suffix("</sheetData>").unwrap().to_owned()
}

#[test]
fn a_change_leaves_every_other_byte_of_the_sheet() {
    let before = "<sheetPr><unknown a='1'/></sheetPr><dimension ref=\"A1:C2\"/>\
                  <sheetData>\n <row r=\"1\" spans=\"1:3\" x=\"y\"><c r=\"A1\" s=\"2\" ph=\"1\"><v>1</v></c>\n \
                  <c   r='B1' t=\"s\"><v>0</v></c></row>";
    let after = "<row r=\"2\" ht=\"30\"><c r=\"C2\"><v>1.50</v></c></row></sheetData><novelty>&#65;</novelty>";

    let changed = change_sheet(&format!("{before}{after}"), &[number("A1", 2.5)]).unwrap();

    let expected = before.replace("<v>1</v>", "<v>2.5</v>");
    assert_eq!(changed, format!("{expected}{after}"));
}

#[test]
fn new_cells_go_where_they_belong() {
    let rows = "<row r=\"2\"><c r=\"B2\"><v>1</v></c><c r=\"D2\"><v>2</v></c></row><row r=\"5\"/>";
    let changes = [
        number("C1", 10.0),
        number("A2", 11.0),
        number("C2", 12.0),
        number("E2", 13.0),
        number("A4", 14.0),
        number("B5", 15.0),
        number("A7", 16.0),
    ];

    assert_eq!(
        change_rows(rows, &changes),
        "<row r=\"1\"><c r=\"C1\"><v>10</v></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>11</v></c><c r=\"B2\"><v>1</v></c><c r=\"C2\"><v>12</v></c>\
         <c r=\"D2\"><v>2</v></c><c r=\"E2\"><v>13</v></c></row>\
         <row r=\"4\"><c r=\"A4\"><v>14</v></c></row>\
         <row r=\"5\"><c r=\"B5\"><v>15</v></c></row>\
         <row r=\"7\"><c r=\"A7\"><v>16</v></c></row>"
    );
}

#[test]
fn a_new_cell_takes_the_format_of_its_row_or_column_and_widens_the_used_area() {
    let content = "<dimension ref=\"B2\"/><cols><col min=\"3\" max=\"4\" style=\"1\"/></cols>\
                   <sheetData><row r=\"2\" s=\"3\" customFormat=\"1\"><c r=\"B2\"><v>1</v></c></row></sheetData>";

    let changed = change_sheet(content, &[number("C2", 5.0), number("D3", 6.0)]).unwrap();

    assert_eq!(
        changed,
        "<dimension ref=\"B2:D3\"/><cols><col min=\"3\" max=\"4\" style=\"1\"/></cols>\
         <sheetData><row r=\"2\" s=\"3\" customFormat=\"1\"><c r=\"B2\"><v>1</v></c>\
         <c r=\"C2\" s=\"3\"><v>5</v></c></row>\
         <row r=\"3\"><c r=\"D3\" s=\"1\"><v>6</v></c></row></sheetData>"
    );
}

/// As the reader takes them. Excel writes no such file.
#[test]
fn of_two_entries_for_a_column_the_later_one_counts() {
    let cols =
        "<cols><col min=\"1\" max=\"5\" style=\"1\"/><col min=\"3\" max=\"3\" style=\"2\"/></cols>";

    let changed = change_sheet(&format!("{cols}<sheetData/>"), &[number("C1", 5.0)]).unwrap();
    assert_eq!(
        changed,
        format!("{cols}<sheetData><row r=\"1\"><c r=\"C1\" s=\"2\"><v>5</v></c></row></sheetData>")
    );
}

#[test]
fn a_sheet_without_cells_gets_some_and_a_sheet_without_a_place_refuses() {
    let changed = change_sheet("<sheetData />", &[number("B1", 1.0)]).unwrap();
    assert_eq!(
        changed,
        "<sheetData><row r=\"1\"><c r=\"B1\"><v>1</v></c></row></sheetData>"
    );

    let fault = change_sheet("<cols/>", &[number("B1", 1.0)]).unwrap_err();
    assert_eq!(
        fault.kind(),
        ErrorKind::Change(ChangeFault::NoPlaceForCells)
    );
}

#[test]
fn a_cleared_cell_stays_only_where_its_own_or_an_outer_format_would_show() {
    let cols = "<cols><col min=\"1\" max=\"1\" style=\"1\"/></cols><sheetData><row r=\"1\">";
    let row = "<sheetData><row r=\"1\" s=\"1\" customFormat=\"1\">";
    let plain = "<sheetData><row r=\"1\">";
    let one = "<c r=\"A1\"><v>1</v></c>";
    let styled = "<c r=\"A1\" s=\"2\"><v>1</v></c><c r=\"B1\"><v>2</v></c>";

    for (start, before, after, addresses) in [
        (cols, one, "<c r=\"A1\"/>", &["A1"][..]),
        (row, one, "<c r=\"A1\"/>", &["A1"]),
        (plain, styled, "<c r=\"A1\" s=\"2\"/>", &["A1", "B1", "C1"]),
    ] {
        let clears: Vec<_> = addresses
            .iter()
            .map(|address| CellChange {
                at: cell(address),
                content: NewContent::Value(WrittenValue::Blank),
            })
            .collect();
        let content = format!("{start}{before}</row></sheetData>");

        let changed = change_sheet(&content, &clears).unwrap();

        assert_eq!(changed, format!("{start}{after}</row></sheetData>"));
    }
}

/// The cell with the text of a shared formula changes, so the others need the text themselves.
#[test]
fn the_other_cells_of_a_shared_formula_keep_it() {
    let rows = "<row r=\"1\"><c r=\"B1\"><f t=\"shared\" ref=\"B1:B3\" si=\"0\">A1&lt;2</f><v>1</v></c></row>\
                <row r=\"2\"><c r=\"B2\" s=\"1\"><f t=\"shared\" si=\"0\"/><v>2</v></c></row>\
                <row r=\"3\"><c r=\"B3\"><f t=\"shared\" si=\"0\"/><v>3</v></c></row>";
    let new_result = CellChange {
        at: cell("B3"),
        content: NewContent::Result(WrittenValue::ResultText("<")),
    };

    assert_eq!(
        change_rows(rows, &[number("B1", 9.0), new_result]),
        "<row r=\"1\"><c r=\"B1\"><v>9</v></c></row>\
         <row r=\"2\"><c r=\"B2\" s=\"1\"><f>A1&lt;2 moved 1 down</f><v>2</v></c></row>\
         <row r=\"3\"><c r=\"B3\" t=\"str\"><f>A1&lt;2 moved 2 down</f><v>&lt;</v></c></row>"
    );
}

#[test]
fn a_cell_that_a_formula_fills_cannot_change_alone() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:B2\">X</f><v>1</v></c>\
                <c r=\"B1\"><v>2</v></c></row><row r=\"2\"><c r=\"A2\"><v>3</v></c></row>";
    let content = format!("<sheetData>{rows}</sheetData>");
    for address in ["B1", "A2", "B2"] {
        let fault = change_sheet(&content, &[number(address, 9.0)]).unwrap_err();
        assert_eq!(
            fault.kind(),
            ErrorKind::Change(ChangeFault::InsideArray),
            "{address}"
        );
    }

    assert_eq!(
        change_rows(rows, &[number("A1", 9.0)]),
        "<row r=\"1\"><c r=\"A1\"><v>9</v></c></row><row r=\"2\"></row>",
        "the cells it filled are blank without it"
    );
}

#[test]
fn a_spill_can_grow_shrink_and_be_blocked() {
    let rows = "<row r=\"1\"><c r=\"A1\" cm=\"1\"><f t=\"array\" ref=\"A1:A2\" ca=\"1\">X</f><v>1</v></c></row>\
                <row r=\"2\"><c r=\"A2\"><v>2</v></c></row>";
    let result = |address, content| CellChange {
        at: cell(address),
        content,
    };
    let text = NewContent::Result(WrittenValue::ResultText("b"));
    let grown = NewContent::ResultWithArea {
        value: WrittenValue::ResultText("a"),
        area: area("A1:A3"),
    };
    assert_eq!(
        change_rows(rows, &[result("A1", grown), result("A2", text), result("A3", text)]),
        "<row r=\"1\"><c r=\"A1\" cm=\"1\" t=\"str\"><f t=\"array\" ca=\"1\" ref=\"A1:A3\">X</f><v>a</v></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"str\"><v>b</v></c></row>\
         <row r=\"3\"><c r=\"A3\" t=\"str\"><v>b</v></c></row>"
    );

    let blocked = NewContent::ResultWithArea {
        value: WrittenValue::Error(CellError::Spill),
        area: area("A1"),
    };
    assert_eq!(
        change_rows(rows, &[result("A1", blocked), number("A2", 5.0)]),
        "<row r=\"1\"><c r=\"A1\" cm=\"1\" t=\"e\"><f t=\"array\" ca=\"1\" aca=\"1\" ref=\"A1\">X</f><v>#VALUE!</v></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>5</v></c></row>"
    );
}

/// A workbook with a list of its formulas and a part that nobody knows.
fn write_workbook_with_chain(signature: bool) -> Vec<u8> {
    let part = |name: &str| Target::Part(name.to_owned());
    let mut package = PackageWriter::new(Vec::new());
    package
        .relate(&format!("{OFFICE}/officeDocument"), part("xl/workbook.xml"))
        .unwrap();

    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let mut workbook = package.start_part("xl/workbook.xml", "main").unwrap();
    for (kind, name) in [("worksheet", SHEET_PART), ("calcChain", "xl/calcChain.xml")] {
        workbook
            .relate(&format!("{OFFICE}/{kind}"), part(name))
            .unwrap();
    }
    let workbook_xml =
        format!("<workbook xmlns=\"{main}\" xmlns:r=\"{OFFICE}\">{ONE_SHEET}</workbook>");
    workbook.write(workbook_xml.as_bytes()).unwrap();
    package = workbook.finish().unwrap();

    let sheet_xml = format!(
        "<worksheet xmlns=\"{main}\"><sheetData><row r=\"1\"><c r=\"A1\"><f>1+1</f><v>2</v></c>\
         </row></sheetData></worksheet>"
    );
    for (name, content) in [
        (SHEET_PART, sheet_xml.as_str()),
        ("xl/calcChain.xml", "<calcChain/>"),
        ("custom/strange.bin", "\u{0}any bytes"),
        ("_xmlsignatures/sig1.xml", "<Signature/>"),
    ] {
        if name.starts_with("_xmlsignatures") && !signature {
            continue;
        }

        let mut written = package.start_part(name, "").unwrap();
        written.write(content.as_bytes()).unwrap();
        package = written.finish().unwrap();
    }

    package.finish().unwrap()
}

#[test]
fn the_list_of_formulas_goes_when_a_formula_goes() {
    let file = write_workbook_with_chain(false);
    let names = |bytes: &[u8]| -> Vec<String> {
        let package = PackageReader::open(Cursor::new(bytes), &Limits::default()).unwrap();
        package.part_names().map(str::to_owned).collect()
    };

    let new_result = CellChange {
        at: cell("A1"),
        content: NewContent::Result(WrittenValue::Number(3.0)),
    };
    let recalculated = change_file(&file, &[new_result]).unwrap();
    assert_eq!(names(&recalculated), names(&file));

    let without_formula = change_file(&file, &[number("A1", 7.0)]).unwrap();
    let mut other_names = names(&file);
    other_names.retain(|name| name != "xl/calcChain.xml");
    assert_eq!(names(&without_formula), other_names);
    for list in ["[Content_Types].xml", "xl/_rels/workbook.xml.rels"] {
        assert!(!part_text(&without_formula, list).contains("calcChain"));
    }
    assert_eq!(
        part_text(&without_formula, "custom/strange.bin"),
        "\u{0}any bytes"
    );
}

#[test]
fn a_signed_workbook_refuses_a_change() {
    let file = write_workbook_with_chain(true);

    let fault = change_file(&file, &[number("A1", 7.0)]).unwrap_err();

    assert_eq!(fault.kind(), ErrorKind::Change(ChangeFault::Signed));
}
