use std::fmt::Write;
use std::io::Cursor;

use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Lines;
use sheetwrite_document::cells::BlockCell;
use sheetwrite_document::cells::CellOffset;
use sheetwrite_document::problem::AffectedFormulas;
use sheetwrite_document::problem::Problem;
use sheetwrite_document::problem::ProblemCode;

use crate::error::Error;
use crate::error::ErrorKind;
use crate::error::Limits;
use crate::error::PackageFault;
use crate::error::Result;
use crate::error::SheetFault;
use crate::sheet::ColumnSettings;
use crate::sheet::ColumnWidth;
use crate::sheet::FileFormula;
use crate::sheet::FormulaKind;
use crate::sheet::FormulaText;
use crate::sheet::RowHeight;
use crate::sheet::RowSettings;
use crate::workbook::DateSystem;
use crate::workbook::Visibility;
use crate::workbook::WorkbookReader;
use crate::PackageWriter;
use crate::Target;

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

struct Spelled;

impl FormulaText for Spelled {
    fn convert(&mut self, _at: CellPos, formula: FileFormula<'_>, text: &mut String) {
        text.push_str(formula.text);
        match formula.kind {
            FormulaKind::Normal => {}
            FormulaKind::Shared(index) => write!(text, " shared {index}").unwrap(),
            FormulaKind::Array => text.push_str(" array"),
        }

        if formula.is_marked {
            text.push_str(" marked");
        }
    }
}

/// Six formats that are all the same.
const STYLES: &str = "<cellXfs><xf/><xf/><xf/><xf/><xf/><xf/></cellXfs>";

fn write_workbook(workbook: &str, strings: &str, sheet: &str) -> Vec<u8> {
    write_styled_workbook(workbook, strings, STYLES, sheet)
}

pub(crate) fn write_styled_workbook(
    workbook: &str,
    strings: &str,
    styles: &str,
    sheet: &str,
) -> Vec<u8> {
    let mut package = PackageWriter::new(Vec::new());
    let main = Target::Part("xl/workbook.xml".to_owned());
    package
        .relate(&format!("{OFFICE}/officeDocument"), main)
        .unwrap();

    let mut part = package.start_part("xl/workbook.xml", "").unwrap();
    for (kind, name) in [
        ("worksheet", "xl/sheet.xml"),
        ("sharedStrings", "xl/strings.xml"),
        ("chartsheet", "xl/chartsheets/sheet1.xml"),
        ("worksheet", "xl/SHEET.xml"),
        ("styles", "xl/styles.xml"),
    ] {
        let target = Target::Part(name.to_owned());
        part.relate(&format!("{OFFICE}/{kind}"), target).unwrap();
    }

    for (name, root, content) in [
        ("xl/strings.xml", "workbook", workbook),
        ("xl/styles.xml", "sst", strings),
        ("xl/sheet.xml", "styleSheet", styles),
        ("xl/chartsheets/sheet1.xml", "worksheet", sheet),
        ("", "chartsheet", ""),
    ] {
        let xml = format!("<{root} xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\">{content}</{root}>");
        part.write(xml.as_bytes()).unwrap();
        let package = part.finish().unwrap();
        if name.is_empty() {
            return package.finish().unwrap();
        }

        part = package.start_part(name, "").unwrap();
    }

    unreachable!("the last part ends the file")
}

pub(crate) const ONE_SHEET: &str =
    "<sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"rId1\"/></sheets>";

pub(crate) type ReadCells = (Vec<String>, Vec<ProblemCode>);

/// Without those about content that isn't read.
pub(crate) fn kept_differently<'a>(
    problems: impl IntoIterator<Item = &'a Problem>,
) -> Vec<ProblemCode> {
    let codes = problems.into_iter().map(|problem| problem.code);
    codes
        .filter(|code| {
            !matches!(
                code,
                ProblemCode::ContentNotRead | ProblemCode::CalculationContentNotRead
            )
        })
        .collect()
}

fn read_cells(file: &[u8]) -> Result<ReadCells> {
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default())?;
    let mut sheet = workbook.sheet(0)?.unwrap();
    let mut cells = Vec::new();

    while let Some(placed) = sheet.next_block(&mut Spelled)? {
        let content = placed.block.content().unwrap();
        let styles = placed.block.styles().unwrap();
        let size = placed.block.size();
        let (rows, columns) = (size.rows.get(), size.columns.get());

        for index in 0..rows * columns {
            let (row, column) = (index.div_euclid(columns), index.rem_euclid(columns));
            let offset = CellOffset { row, column };
            let cell = content.cell(offset).unwrap();
            let style = styles.style(offset).unwrap();
            if style == 0 && matches!(cell, BlockCell::Blank) {
                continue;
            }

            let at = (
                placed.first.row.index() + row,
                placed.first.col.index() + column,
            );

            cells.push((at, format!("{style} {}", spell(cell))));
        }
    }

    cells.sort();
    let spelled = cells
        .into_iter()
        .map(|((row, column), cell)| format!("{row},{column} {cell}"))
        .collect();
    let problems = kept_differently(sheet.problems());
    Ok((spelled, problems))
}

fn spell(cell: BlockCell<'_>) -> String {
    match cell {
        BlockCell::Blank => "blank".to_owned(),
        BlockCell::Number(number) => number.to_string(),
        BlockCell::Text(text) => format!("{text:?}"),
        BlockCell::Bool(is_true) => is_true.to_string(),
        BlockCell::Error(error) => error.shown_text().to_owned(),
        BlockCell::NotLoaded => "not loaded".to_owned(),
        BlockCell::Formula(formula) => {
            let spill = formula
                .held_spill()
                .map(|size| format!(" fills {}x{}", size.rows, size.columns))
                .unwrap_or_default();
            let saved = formula.saved().map_or_else(String::new, spell);
            format!("={}{spill} -> {saved}", formula.text())
        }
    }
}

pub(crate) fn read_sheet(rows: &str) -> Result<ReadCells> {
    let strings = "<si><t>zero</t></si><si><r><t>on</t></r><r><t xml:space=\"preserve\">e </t></r>\
                   <rPh><t>no</t></rPh></si>";
    let sheet = format!("<dimension ref=\"A1\"/><sheetData>{rows}</sheetData><pageMargins/>");
    read_cells(&write_workbook(ONE_SHEET, strings, &sheet))
}

#[test]
fn reads_every_kind_of_value() {
    let (cells, problems) = read_sheet(
        "<row r=\"2\" spans=\"1:9\"><c r=\"B2\"><v>12</v></c><c r=\"C2\" s=\"3\"><v> -1.5E-3 </v></c>\
         <c r=\"D2\" t=\"b\"><v>1</v></c><c r=\"E2\" t=\"e\"><v>#N/A</v></c>\
         <c r=\"F2\" t=\"s\"><v>1</v></c><c r=\"G2\" t=\"inlineStr\"><is><t>in_x000D_&lt;</t></is></c>\
         <c r=\"H2\" s=\"4\"/><c r=\"I2\"/></row>\
         <row><c><v>1</v></c><c t=\"str\"><v></v></c><c t=\"e\"><v>#FIELD!</v></c>\
         <c t=\"d\"><v>2024-01-02</v></c></row>",
    )
    .unwrap();

    assert_eq!(
        cells,
        [
            "1,1 0 12",
            "1,2 3 -0.0015",
            "1,3 0 true",
            "1,4 0 #N/A",
            "1,5 0 \"one \"",
            "1,6 0 \"in\\r<\"",
            "1,7 4 blank",
            "2,0 0 1",
            "2,1 0 \"\"",
            "2,2 0 #VALUE!",
            "2,3 0 45293",
        ]
    );

    assert_eq!(problems, [ProblemCode::UnknownErrorValue]);
}

/// The texts are the ones Excel wrote for these numbers.
#[test]
fn reads_the_dates_of_a_strict_file() {
    for (system, written, number) in [
        ("0", "2024-01-02", "45293"),
        ("0", "2024-01-02T12:00:00.000", "45293.5"),
        (
            "0",
            "2024-01-02T02:57:46.6665694909170300",
            "45293.123456789",
        ),
        ("0", "06:00:00.000", "0.25"),
        ("0", "PT36H0M0.000S", "1.5"),
        ("0", "1899-12-30", "0"),
        ("0", "1900-02-28", "60"),
        ("0", "1900-03-01", "61"),
        ("0", "9999-12-31", "2958465"),
        ("1", "1904-01-01", "0"),
        ("1", "1904-02-29", "59"),
        ("1", "2028-01-03", "45293"),
        ("1", "PT35124H0M0.000S", "1.5"),
        ("0", "1899-12-29", "\"1899-12-29\""),
        ("0", "2023-02-29", "\"2023-02-29\""),
        ("0", "2024-13-01", "\"2024-13-01\""),
        ("0", "2024-01-02T25:00:00", "\"2024-01-02T25:00:00\""),
    ] {
        let workbook = format!("<workbookPr date1904=\"{system}\"/>{ONE_SHEET}");
        let sheet = format!("<sheetData><row><c t=\"d\"><v>{written}</v></c></row></sheetData>");
        let (cells, problems) = read_cells(&write_workbook(&workbook, "", &sheet)).unwrap();

        assert_eq!(cells, [format!("0,0 0 {number}")], "{written}");
        let is_text = number.starts_with('"');
        assert_eq!(
            problems.contains(&ProblemCode::DateText),
            is_text,
            "{written}"
        );
    }
}

/// Excel saves what a formula fills into other cells as if it had been typed there.
#[test]
fn leaves_out_the_values_that_formulas_fill_in() {
    let (cells, problems) = read_sheet(
        "<row r=\"1\"><c r=\"A1\" cm=\"1\"><f t=\"array\" ref=\"A1:B2\">SEQUENCE(2,2)</f><v>1</v></c>\
         <c r=\"B1\"><v>2</v></c><c r=\"C1\"><v>9</v></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>3</v></c><c r=\"B2\" s=\"5\"><v>4</v></c>\
         <c r=\"C2\"><f t=\"shared\" ref=\"C2:C3\" si=\"0\">A2*2</f><v>6</v></c></row>\
         <row r=\"3\"><c r=\"A3\"><v>7</v></c><c r=\"C3\"><f t=\"shared\" si=\"0\"/><v>14</v></c>\
         <c r=\"D3\" t=\"str\"><f>\"x\"&amp;1</f><v>x1</v></c>\
         <c r=\"E3\"><f t=\"dataTable\" ref=\"E3:E4\" r1=\"A1\"/><v>8</v></c></row>",
    )
    .unwrap();

    assert_eq!(
        cells,
        [
            "0,0 0 =SEQUENCE(2,2) array marked fills 2x2 -> 1",
            "0,2 0 9",
            "1,1 5 blank",
            "1,2 0 =A2*2 shared 0 -> 6",
            "2,0 0 7",
            "2,2 0 = shared 0 -> 14",
            "2,3 0 =\"x\"&1 -> \"x1\"",
            "2,4 0 8",
        ]
    );

    assert_eq!(problems, [ProblemCode::DataTable]);
}

/// Excel opens such a file. The second formula can't spill there, so its cells keep their values.
#[test]
fn the_first_of_two_overlapping_areas_wins() {
    let (cells, problems) = read_sheet(
        "<row r=\"1\"><c r=\"B1\"><f t=\"array\" ref=\"B1:B3\">X</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><f t=\"array\" ref=\"A2:C2\">Y</f></c><c r=\"B2\"><v>1</v></c>\
         <c r=\"C2\"><v>2</v></c></row>\
         <row r=\"3\"><c r=\"A3\"><v>3</v></c><c r=\"B3\"><v>4</v></c><c r=\"C3\"><v>5</v></c></row>",
    )
    .unwrap();

    assert_eq!(
        cells,
        [
            "0,1 0 =X array fills 3x1 -> blank",
            "1,0 0 =Y array -> blank",
            "1,2 0 2",
            "2,0 0 3",
            "2,2 0 5",
        ]
    );
    assert_eq!(problems, [ProblemCode::OverlappingArray]);
}

#[test]
fn an_area_that_ended_frees_its_columns() {
    let (cells, _problems) = read_sheet(
        "<row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:B2\">X</f></c>\
         <c r=\"D1\"><f t=\"array\" ref=\"D1:D3\">Y</f></c></row>\
         <row r=\"2\"><c r=\"B2\"><v>1</v></c><c r=\"C2\"><v>2</v></c></row>\
         <row r=\"3\"><c r=\"A3\"><v>3</v></c><c r=\"B3\"><f t=\"array\" ref=\"B3:C4\">Z</f></c>\
         <c r=\"D3\"><v>4</v></c></row>\
         <row r=\"4\"><c r=\"B4\"><v>5</v></c><c r=\"D4\"><v>6</v></c></row>",
    )
    .unwrap();

    assert_eq!(
        cells,
        [
            "0,0 0 =X array fills 2x2 -> blank",
            "0,3 0 =Y array fills 3x1 -> blank",
            "1,2 0 2",
            "2,0 0 3",
            "2,1 0 =Z array fills 2x2 -> blank",
            "3,3 0 6",
        ]
    );
}

#[test]
fn reads_cells_far_apart() {
    let (cells, _problems) = read_sheet(
        "<row r=\"1\"><c r=\"XFD1\"><v>1</v></c><c r=\"A1\"><v>2</v></c></row>\
         <row r=\"1024\"><c r=\"Q1024\"><v>3</v></c></row>\
         <row r=\"1025\"><c r=\"Q1025\"><v>4</v></c></row>\
         <row r=\"1048576\"><c r=\"XFD1048576\"><v>5</v></c></row>",
    )
    .unwrap();

    assert_eq!(
        cells,
        [
            "0,0 0 2",
            "0,16383 0 1",
            "1023,16 0 3",
            "1024,16 0 4",
            "1048575,16383 0 5",
        ]
    );
}

#[test]
fn refuses_cells_that_make_no_sense() {
    for (rows, fault) in [
        ("<row r=\"2\"/><row r=\"2\"/>", SheetFault::RowOrder),
        ("<row r=\"0\"/>", SheetFault::Address),
        ("<row r=\"1048577\"/>", SheetFault::Address),
        ("<row r=\"1\"><c r=\"A2\"/></row>", SheetFault::Address),
        ("<row r=\"1\"><c r=\"XFE1\"/></row>", SheetFault::Address),
        ("<row><c s=\"x\"/></row>", SheetFault::Style),
        ("<row><c s=\"6\"/></row>", SheetFault::Style),
        ("<row><c><v>1,5</v></c></row>", SheetFault::Value),
        ("<row><c><v>inf</v></c></row>", SheetFault::Value),
        (
            "<row><c t=\"s\"><v>2</v></c></row>",
            SheetFault::SharedString,
        ),
        ("<row><c><f t=\"shared\"/></c></row>", SheetFault::Formula),
        (
            "<row><c><f t=\"array\" ref=\"?\"/></c></row>",
            SheetFault::Formula,
        ),
        (
            "<row><c r=\"B1\"><f t=\"array\" ref=\"A1:C9\"/></c></row>",
            SheetFault::Formula,
        ),
    ] {
        let error: Error = read_sheet(rows).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Sheet(fault), "{rows}");
        assert_eq!(error.part(), Some("xl/sheet.xml"), "{rows}");
    }
}

#[test]
fn decodes_escaped_characters() {
    for (written, text) in [
        ("a_x000D__x000A_b", "a\r\nb"),
        ("_x005F_x000D_", "_x000D_"),
        ("_x005F_ and _x00", "_ and _x00"),
        ("_xD83D__xDE00_ _xD83D_", "😀 \u{fffd}"),
        ("snake_x_case_", "snake_x_case_"),
    ] {
        let rows = format!("<row><c t=\"str\"><v>{written}</v></c></row>");
        let (cells, _problems) = read_sheet(&rows).unwrap();
        assert_eq!(cells, [format!("0,0 0 {text:?}")], "{written}");
    }
}

/// The first row, the first column and the number of rows.
type BlockPlace = (u32, u32, u32);

fn read_block_places(rows: &str) -> Vec<BlockPlace> {
    let sheet = format!("<sheetData>{rows}</sheetData>");
    let file = write_workbook(ONE_SHEET, "", &sheet);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut reader = workbook.sheet(0).unwrap().unwrap();

    let mut places = Vec::new();
    while let Some(placed) = reader.next_block(&mut Spelled).unwrap() {
        let row_count = placed.block.size().rows.get();
        places.push((
            placed.first.row.index(),
            placed.first.col.index(),
            row_count,
        ));
    }

    places
}

/// With large blocks from the start, a file of 7 KB could take hundreds of megabytes.
#[test]
fn blocks_are_large_only_where_the_sheet_is_full() {
    let filled = "<row><c><v>1</v></c></row>".repeat(2100);
    assert_eq!(
        read_block_places(&filled),
        [
            (0, 0, 16),
            (16, 0, 32),
            (48, 0, 64),
            (112, 0, 128),
            (240, 0, 256),
            (496, 0, 512),
            (1008, 0, 1024),
            (2032, 0, 1024),
        ]
    );

    let far_apart = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"AZ1\"><v>1</v></c></row>\
                     <row r=\"17\"><c r=\"A17\"><v>1</v></c></row>\
                     <row r=\"1048570\"><c r=\"A1048570\"><v>1</v></c></row>";
    assert_eq!(
        read_block_places(far_apart),
        [(0, 0, 16), (16, 0, 16), (1_048_569, 0, 7), (0, 48, 16)]
    );
}

#[test]
fn refuses_a_sheet_listed_twice() {
    let again_by_id = "<sheet name=\"B\" sheetId=\"2\" r:id=\"rId1\"/>";
    let again_by_part = "<sheet name=\"B\" sheetId=\"2\" r:id=\"rId4\"/>";

    for (second, kind) in [
        (again_by_id, ErrorKind::Package(PackageFault::Relationship)),
        (again_by_part, ErrorKind::Sheet(SheetFault::Listing)),
    ] {
        let sheets =
            format!("<sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"rId1\"/>{second}</sheets>");
        let file = write_workbook(&sheets, "", "");
        let error = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap_err();
        assert_eq!(error.kind(), kind, "{second}");
    }
}

#[test]
fn lists_the_sheets() {
    let file = write_workbook(
        "<workbookPr date1904=\"1\"/><sheets><sheet name=\"A &amp; B\" sheetId=\"1\" r:id=\"rId1\"/>\
         <sheet name=\"Chart\" sheetId=\"2\" state=\"veryHidden\" r:id=\"rId3\"/></sheets>",
        "",
        "",
    );

    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();

    assert_eq!(workbook.date_system(), DateSystem::From1904);
    let listed: Vec<(&str, Visibility)> = workbook
        .sheets()
        .iter()
        .map(|sheet| (sheet.name.as_str(), sheet.visibility))
        .collect();
    assert_eq!(
        listed,
        [
            ("A & B", Visibility::Visible),
            ("Chart", Visibility::VeryHidden)
        ]
    );

    assert!(workbook.sheet(0).unwrap().is_some());
    assert!(workbook.sheet(1).unwrap().is_none());
    assert!(workbook.sheet(2).unwrap().is_none());
}

#[test]
fn says_what_it_skipped_and_what_that_can_change() {
    let workbook_xml = format!(
        "<workbookPr date1904=\"1\"/>{ONE_SHEET}<calcPr calcId=\"1\" iterate=\"1\" fullPrecision=\"0\"/><novelty/>\
         <extLst><ext uri=\"{{b58b0392-4F1F-4190-BB64-5DF3571DCE5F}}\"/><ext uri=\"new\"/></extLst>"
    );
    let sheet_xml = "<sheetFormatPr defaultRowHeight=\"15\"/><sheetData>\
         <row r=\"1\" hidden=\"1\"><c r=\"A1\" t=\"e\" vm=\"1\"><v>#VALUE!</v></c>\
         <c r=\"B1\" t=\"e\" vm=\"1\"><f>X</f><v>#VALUE!</v></c></row><row r=\"2\"/>\
         <row r=\"3\" ht=\"0\" customHeight=\"1\"><c r=\"A3\"><v>1</v><odd/></c><even/></row>\
         <row r=\"4\" hidden=\"1\"/><AlternateContent><row r=\"9\"/></AlternateContent></sheetData>\
         <mergeCells><mergeCell ref=\"A1:B1\"/><mergeCell ref=\"A2:B2\"/></mergeCells>\
         <novelty><tableParts/></novelty><tableParts count=\"0\"/>";
    let file = write_workbook(&workbook_xml, "", sheet_xml);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let spell = |skipped: &[Problem]| -> Vec<String> {
        let line = |content: &Problem| {
            let mark = match content.code.affected_formulas() {
                AffectedFormulas::None => "",
                AffectedFormulas::Calling(_) => "?",
                AffectedFormulas::Any => "!",
            };
            format!("{}{mark} {}", content.message, content.count)
        };
        skipped.iter().map(line).collect()
    };

    assert_eq!(
        spell(&workbook.problems().cloned().collect::<Vec<_>>()),
        [
            "The 1904 date system can't be read here.! 1",
            "Iterative calculation can't be read here.! 1",
            "Calculation with displayed precision can't be read here.! 1",
            "The unknown workbook element <novelty> can't be read here.! 1",
            "The unknown extension new can't be read here.! 1",
            "Charts can't be read here. 1",
        ]
    );

    let mut sheet = workbook.sheet(0).unwrap().unwrap();
    while sheet.next_block(&mut Spelled).unwrap().is_some() {}

    let hidden = sheet.rows().iter().filter(|run| run.hides_cells());
    let hidden_rows: Vec<_> = hidden
        .map(|run| (run.rows.first(), run.rows.last()))
        .collect();
    assert_eq!(hidden_rows, [(0, 0), (2, 2), (3, 3)]);
    assert_eq!(
        spell(sheet.problems()),
        [
            "Pictures and data types in cells can't be read here.! 1",
            "The unknown cell element <odd> can't be read here.! 1",
            "The unknown row element <even> can't be read here.! 1",
            "The unknown sheet element <AlternateContent> can't be read here.! 1",
            "Merged cells can't be read here. 2",
            "The unknown sheet element <novelty> can't be read here.! 1",
        ]
    );
}

/// A workbook of one sheet with rich values: the content of its parts, without their root elements.
fn write_rich_workbook(sheet: &str, metadata: &str, values: &str, kinds: &str) -> Vec<u8> {
    const RICH: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
    const RICH_KIND: &str = "http://schemas.microsoft.com/office/2017/06/relationships";

    let part = |kind: &str, name: &str| {
        let target = Target::Part(format!("xl/{name}.xml"));
        (format!("{OFFICE}/{kind}"), target)
    };
    let rich = |kind: &str| {
        (
            format!("{RICH_KIND}/{kind}"),
            Target::Part(format!("xl/{kind}.xml")),
        )
    };
    let mut package = PackageWriter::new(Vec::new());
    let (main_kind, main_part) = part("officeDocument", "workbook");
    package.relate(&main_kind, main_part).unwrap();
    for (name, root, namespace, content, relationships) in [
        (
            "workbook",
            "workbook",
            MAIN,
            ONE_SHEET,
            vec![
                part("worksheet", "sheet"),
                part("sheetMetadata", "metadata"),
                rich("rdRichValue"),
                rich("rdRichValueStructure"),
            ],
        ),
        ("sheet", "worksheet", MAIN, sheet, vec![]),
        ("metadata", "metadata", MAIN, metadata, vec![]),
        ("rdRichValue", "rvData", RICH, values, vec![]),
        ("rdRichValueStructure", "rvStructures", RICH, kinds, vec![]),
    ] {
        let mut writing = package.start_part(&format!("xl/{name}.xml"), "").unwrap();
        for (kind, target) in relationships {
            writing.relate(&kind, target).unwrap();
        }

        let xml = format!("<{root} xmlns=\"{namespace}\" xmlns:r=\"{OFFICE}\">{content}</{root}>");
        writing.write(xml.as_bytes()).unwrap();
        package = writing.finish().unwrap();
    }

    package.finish().unwrap()
}

/// One value with a `#SPILL!`, one with a `#CALC!` in another place, and one that is no error.
#[test]
fn reads_the_newer_errors() {
    let entry = |index: u32| {
        format!("<bk><extLst><ext uri=\"x\"><r:rvb i=\"{index}\"/></ext></extLst></bk>")
    };
    let metadata = format!(
        "<metadataTypes><metadataType name=\"XLDAPR\"/><metadataType name=\"XLRICHVALUE\"/>\
         </metadataTypes><futureMetadata name=\"XLDAPR\"><bk/></futureMetadata>\
         <futureMetadata name=\"XLRICHVALUE\">{}{}{}</futureMetadata>\
         <cellMetadata><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata>\
         <valueMetadata><bk><rc t=\"2\" v=\"2\"/></bk><bk><rc t=\"2\" v=\"1\"/></bk>\
         <bk><rc t=\"2\" v=\"0\"/></bk><bk><rc t=\"1\" v=\"1\"/></bk></valueMetadata>",
        entry(0),
        entry(1),
        entry(2)
    );
    let cells: String = [1, 2, 3, 4, 9]
        .map(|rich_value| format!("<c t=\"e\" vm=\"{rich_value}\"><v>#VALUE!</v></c>"))
        .concat();
    let other = "<c t=\"e\" vm=\"3\"><v>#N/A</v></c>";
    let sheet = format!("<sheetData><row r=\"1\">{cells}{other}</row></sheetData>");

    let values = "<rv s=\"1\"><v>8</v><v>0</v></rv><rv s=\"0\"><v>8</v><v>13</v></rv>\
                  <rv s=\"2\"><v>13</v></rv>";
    let kinds = "<s t=\"_error\"><k n=\"colOffset\"/><k n=\"errorType\"/></s>\
                 <s t=\"_error\"><k n=\"errorType\"/><k n=\"subType\"/></s>\
                 <s t=\"_localImage\"><k n=\"errorType\"/></s>";

    let file = write_rich_workbook(&sheet, &metadata, values, kinds);
    let (read, _) = read_cells(&file).unwrap();
    assert_eq!(
        read,
        [
            "0,0 0 #VALUE!",
            "0,1 0 #CALC!",
            "0,2 0 #SPILL!",
            "0,3 0 #VALUE!",
            "0,4 0 #VALUE!",
            "0,5 0 #N/A"
        ]
    );
}

#[test]
fn gives_a_sheet_without_its_rows() {
    // More than the reader holds at a time.
    let rows: String = (1..5000)
        .map(|row| format!("<row r=\"{row}\"><c r=\"A{row}\"><v>{row}</v></c><!-- a --></row>"))
        .collect();
    let before = "<!-- a &amp; b --><cols><col min=\"1\" max=\"2\"/></cols>";
    let after = "<mergeCells><mergeCell ref=\"A1:B2\"/></mergeCells><x><![CDATA[<row>]]></x>";

    for (written, kept) in [
        (
            format!("<sheetData a=\"1\">{rows}</sheetData >"),
            "<sheetData a=\"1\"></sheetData >",
        ),
        ("<sheetData/>".to_owned(), "<sheetData/>"),
        (String::new(), ""),
    ] {
        let file = write_workbook(ONE_SHEET, "", &format!("{before}{written}{after}"));
        let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
        workbook.keep_sheet_markup();
        let mut sheet = workbook.sheet(0).unwrap().unwrap();
        while sheet.next_block(&mut Spelled).unwrap().is_some() {}

        let markup = String::from_utf8(sheet.take_markup()).unwrap();
        let root = format!("<worksheet xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\">");
        assert_eq!(markup, format!("{root}{before}{kept}{after}</worksheet>"));
    }
}

fn read_row_settings(rows: &str) -> Result<Vec<RowSettings>> {
    let sheet = format!("<sheetData>{rows}</sheetData>");
    let file = write_workbook(ONE_SHEET, "", &sheet);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default())?;
    let mut sheet = workbook.sheet(0)?.unwrap();
    while sheet.next_block(&mut Spelled)?.is_some() {}

    Ok(sheet.rows().to_vec())
}

#[test]
fn joins_rows_with_the_same_settings() {
    let read = read_row_settings(
        "<row r=\"1\"/><row r=\"2\" ht=\"30.5\" customHeight=\"1\" s=\"1\"/>\
         <row ht=\"30.5\" customHeight=\"1\"/><row r=\"5\" ht=\"30.5\" customHeight=\"1\"/>\
         <row r=\"6\" s=\"1\" customFormat=\"1\" hidden=\"1\" outlineLevel=\"2\" collapsed=\"1\"/>",
    );

    let tall = |first, last| RowSettings {
        rows: Lines::between(Axis::Row, first, last).unwrap(),
        height: Some(RowHeight {
            points: 30.5,
            is_custom: true,
        }),
        style: None,
        is_hidden: false,
        outline_level: 0,
        is_collapsed: false,
    };
    let closed = RowSettings {
        height: None,
        style: Some(1),
        is_hidden: true,
        outline_level: 2,
        is_collapsed: true,
        ..tall(5, 5)
    };
    assert_eq!(read.unwrap(), [tall(1, 2), tall(4, 4), closed]);
}

#[test]
fn refuses_impossible_rows() {
    for (attributes, fault) in [
        ("ht=\"-1\"", SheetFault::Row),
        ("ht=\"tall\"", SheetFault::Row),
        ("outlineLevel=\"8\"", SheetFault::Row),
        ("s=\"999\" customFormat=\"1\"", SheetFault::Style),
    ] {
        let refused = read_row_settings(&format!("<row r=\"1\" {attributes}/>")).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::Sheet(fault));
    }
}

fn read_column_settings(columns: &str) -> Result<Vec<ColumnSettings>> {
    let sheet = format!("<cols>{columns}</cols><sheetData/>");
    let file = write_workbook(ONE_SHEET, "", &sheet);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default())?;
    let mut sheet = workbook.sheet(0)?.unwrap();
    while sheet.next_block(&mut Spelled)?.is_some() {}

    Ok(sheet.columns().to_vec())
}

#[test]
fn reads_columns_as_the_file_has_them() {
    let columns = |first, last| Lines::between(Axis::Column, first, last).unwrap();
    let read = read_column_settings(
        "<col min=\"1\" max=\"2\" width=\"11.42578125\" style=\"1\" customWidth=\"1\"/></cols><cols>\
         <col min=\"4\" max=\"16384\" width=\"0\" hidden=\"1\" bestFit=\"1\" outlineLevel=\"7\" \
          collapsed=\"1\"/>",
    );

    let set = ColumnSettings {
        columns: columns(0, 1),
        width: Some(ColumnWidth {
            digits: 11.425_781_25,
            is_custom: true,
            is_fitted: false,
        }),
        style: 1,
        is_hidden: false,
        outline_level: 0,
        is_collapsed: false,
    };
    let hidden = ColumnSettings {
        columns: columns(3, 16_383),
        width: Some(ColumnWidth {
            digits: 0.0,
            is_custom: false,
            is_fitted: true,
        }),
        style: 0,
        is_hidden: true,
        outline_level: 7,
        is_collapsed: true,
    };
    assert_eq!(read.unwrap(), [set, hidden]);
}

#[test]
fn refuses_impossible_columns() {
    let too_many: String = (0..16_385)
        .map(|width| format!("<col min=\"1\" max=\"1\" width=\"{width}\"/>"))
        .collect();
    let cases = [
        ("<col min=\"0\" max=\"1\"/>", SheetFault::Column),
        ("<col min=\"2\" max=\"1\"/>", SheetFault::Column),
        ("<col min=\"1\" max=\"16385\"/>", SheetFault::Column),
        ("<col min=\"1\"/>", SheetFault::Column),
        (
            "<col min=\"1\" max=\"1\" width=\"-1\"/>",
            SheetFault::Column,
        ),
        (
            "<col min=\"1\" max=\"1\" outlineLevel=\"8\"/>",
            SheetFault::Column,
        ),
        (
            "<col min=\"1\" max=\"1\" style=\"999\"/>",
            SheetFault::Style,
        ),
        (&too_many, SheetFault::Column),
    ];

    for (columns, fault) in cases {
        let refused = read_column_settings(columns).unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::Sheet(fault));
    }
}

#[test]
fn names_only_so_many_kinds_of_unknown_content() {
    let elements: String = (0..50_000).map(|index| format!("<x{index}/>")).collect();
    let file = write_workbook(&format!("{ONE_SHEET}{elements}<x7/>"), "", "");

    let workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();

    let counts: Vec<u32> = workbook.problems().map(|content| content.count).collect();
    assert_eq!((counts.len(), counts[7], counts[100]), (102, 2, 49_900));
}

#[test]
fn an_empty_formula_marks_a_cell_that_an_array_fills() {
    let (cells, _problems) = read_sheet(
        "<row r=\"1\"><c r=\"A1\" cm=\"1\"><f t=\"array\" aca=\"1\" ref=\"A1:A2\" ca=\"1\">X</f>\
         <v>1</v></c></row><row r=\"2\"><c r=\"A2\"><f ca=\"1\"/><v>2</v></c></row>",
    )
    .unwrap();

    assert_eq!(cells, ["0,0 0 =X array marked fills 2x1 -> 1"]);
}

#[test]
fn a_cell_without_a_format_takes_none_from_its_row_or_column() {
    let sheet = "<cols><col min=\"1\" max=\"3\" style=\"1\"/></cols><sheetData>\
         <row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\" s=\"1\"><v>1</v></c><c r=\"C1\"/><c r=\"D1\"/></row>\
         <row r=\"2\" s=\"1\" customFormat=\"1\"><c r=\"A2\"><v>1</v></c></row></sheetData>";
    let file = write_workbook(ONE_SHEET, "", sheet);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut reader = workbook.sheet(0).unwrap().unwrap();

    let mut formats = Vec::new();
    let mut plain_blanks = Vec::new();
    while let Some(placed) = reader.next_block(&mut Spelled).unwrap() {
        let blanks = placed.plain_blanks.iter();
        plain_blanks.extend(blanks.map(|at| (at.row.index(), at.col.index())));
        let columns = placed.block.styles().unwrap().columns();
        for (column, styles) in (placed.first.col.index()..).zip(columns) {
            let rows = (placed.first.row.index()..).zip(styles);
            formats.extend(rows.map(|(row, style)| ((row, column), *style)));
        }
    }

    formats.sort_unstable();
    let found = |at| {
        formats
            .iter()
            .find(|(place, _)| *place == at)
            .map(|(_, style)| *style)
    };
    let shown = [(0, 0), (0, 1), (1, 0)].map(found);
    assert_eq!(shown, [Some(0), Some(1), Some(0)]);
    assert_eq!(plain_blanks, [(0, 2)]);
}
