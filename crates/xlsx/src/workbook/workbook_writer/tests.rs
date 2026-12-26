//! What is written is read again with the reader of this crate and compared.

mod copies;
mod newer_errors;
mod pieces;
mod refusals;

use std::io::Cursor;

use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Lines;
use sheetwrite_base::value::CellError;
use sheetwrite_document::style::Font;
use sheetwrite_document::style::FontName;
use sheetwrite_document::style::FontSize;
use sheetwrite_document::style::Style;

use crate::error::ErrorKind;
use crate::error::Limits;
use crate::error::Result;
use crate::error::SheetFault;
use crate::names::DefinedName;
use crate::sheet::address::parse_area;
use crate::sheet::address::parse_cell;
use crate::sheet::RowSettings;
use crate::sheet::WrittenCell;
use crate::sheet::WrittenFormula;
use crate::sheet::WrittenValue;
use crate::tables::ColumnFormula;
use crate::tables::ColumnTotal;
use crate::tables::Table;
use crate::tables::TableColumn;
use crate::tables::TotalFunction;
use crate::workbook::tests::kept_differently;
use crate::workbook::DateSystem;
use crate::workbook::LinkedCell;
use crate::workbook::LinkedName;
use crate::workbook::LinkedSheet;
use crate::workbook::LinkedValue;
use crate::workbook::LinkedWorkbook;
use crate::workbook::NewSheet;
use crate::workbook::NewWorkbook;
use crate::workbook::Visibility;
use crate::workbook::WorkbookReader;
use crate::PackageReader;

/// What a cell shows with this format in a workbook with this usual one.
pub(crate) fn shown(format: &Style, usual: &Style) -> Style {
    let mut whole = format.clone().as_whole_format();
    let Font { name, size, .. } = &mut whole.font;
    let usual_name = || usual.font.name.clone().or_else(|| FontName::new("Calibri"));
    *name = name.take().or_else(usual_name);
    *size = size
        .or(usual.font.size)
        .or_else(|| FontSize::from_points(11.0));
    whole
}

pub(crate) fn plain_sheet() -> NewSheet {
    NewSheet {
        name: "Data".to_owned(),
        ..NewSheet::default()
    }
}

fn at(address: &str) -> CellPos {
    parse_cell(address.as_bytes()).unwrap()
}

pub(crate) fn cell<'a>(address: &str, value: WrittenValue<'a>) -> WrittenCell<'a> {
    WrittenCell::new(at(address), value)
}

fn formula<'a>(address: &str, text: &'a str, value: WrittenValue<'a>) -> WrittenCell<'a> {
    WrittenCell {
        formula: Some(WrittenFormula::Normal(text)),
        ..cell(address, value)
    }
}

pub(crate) fn write(workbook: NewWorkbook, cells: &[&[WrittenCell<'_>]]) -> Result<Vec<u8>> {
    let mut writer = workbook.write_to(Vec::new())?;
    for of_sheet in cells {
        let mut sheet = writer.start_sheet()?;
        for cell in *of_sheet {
            sheet.write_cell(cell)?;
        }
        writer = sheet.finish()?;
    }

    writer.finish()
}

fn write_sheet(sheet: &NewSheet, cells: &[WrittenCell<'_>]) -> Result<Vec<u8>> {
    write_with_tables(&[], sheet, cells)
}

fn write_with_tables(
    tables: &[Table],
    sheet: &NewSheet,
    cells: &[WrittenCell<'_>],
) -> Result<Vec<u8>> {
    let workbook = NewWorkbook {
        sheets: vec![sheet.clone()],
        tables: tables.to_vec(),
        ..NewWorkbook::default()
    };
    write(workbook, &[cells])
}

pub(crate) fn open(file: Vec<u8>) -> WorkbookReader<Cursor<Vec<u8>>> {
    WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap()
}

pub(crate) fn part(file: &[u8], name: &str) -> String {
    let mut package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut reader = package.part(name).unwrap();
    let mut bytes = Vec::new();
    let mut chunk = [0; 1000];
    loop {
        match crate::error::Input::read(&mut reader, &mut chunk).unwrap() {
            0 => return String::from_utf8(bytes).unwrap(),
            count => bytes.extend_from_slice(&chunk[..count]),
        }
    }
}

pub(crate) fn inside<'a>(xml: &'a str, element: &str) -> &'a str {
    let start = xml.find(&format!("<{element}")).unwrap();
    let end = xml.rfind(&format!("</{element}>")).unwrap();
    &xml[start..end + element.len() + 3]
}

#[test]
fn a_row_opens_for_its_first_cell_and_equal_texts_are_kept_once() {
    let cells = [
        cell("B1", WrittenValue::TypedText("a")),
        cell("C1", WrittenValue::Number(1.5)),
        cell("A3", WrittenValue::Blank),
        cell("A4", WrittenValue::TypedText(" b")),
        cell("B4", WrittenValue::TypedText("a")),
        formula("C4", "B4&\"<\"", WrittenValue::ResultText("a<")),
    ];

    let file = write_sheet(&plain_sheet(), &cells).unwrap();

    assert_eq!(
        inside(&part(&file, "xl/worksheets/sheet1.xml"), "sheetData"),
        "<sheetData><row r=\"1\"><c r=\"B1\" t=\"s\"><v>0</v></c><c r=\"C1\"><v>1.5</v></c></row>\
         <row r=\"4\"><c r=\"A4\" t=\"s\"><v>1</v></c><c r=\"B4\" t=\"s\"><v>0</v></c>\
         <c r=\"C4\" t=\"str\"><f>B4&amp;&quot;&lt;&quot;</f><v>a&lt;</v></c></row></sheetData>"
    );
    assert_eq!(
        inside(&part(&file, "xl/sharedStrings.xml"), "si"),
        "<si><t>a</t></si><si><t xml:space=\"preserve\"> b</t></si>"
    );
}

#[test]
fn cells_out_of_order_are_refused() {
    let one = WrittenValue::Number(1.0);
    for addresses in [["B1", "A1"], ["A2", "B1"], ["A1", "A1"]] {
        let fault = write_sheet(&plain_sheet(), &addresses.map(|address| cell(address, one)));
        assert_eq!(
            fault.unwrap_err().kind(),
            ErrorKind::Sheet(SheetFault::RowOrder),
            "{addresses:?}"
        );
    }
}

/// A hidden row needs its element without cells too, because `SUBTOTAL(109, …)` leaves it out.
#[test]
fn hidden_rows_are_marked_with_and_without_cells() {
    let sheet = NewSheet {
        rows: vec![hidden(0, 1), hidden(3, 3), hidden(5, 5)],
        ..plain_sheet()
    };
    let one = WrittenValue::Number(1.0);

    let file = write_sheet(&sheet, &[cell("A2", one), cell("A3", one), cell("A5", one)]).unwrap();
    assert_eq!(
        inside(&part(&file, "xl/worksheets/sheet1.xml"), "sheetData"),
        "<sheetData><row r=\"1\" hidden=\"1\"/>\
         <row r=\"2\" hidden=\"1\"><c r=\"A2\"><v>1</v></c></row>\
         <row r=\"3\"><c r=\"A3\"><v>1</v></c></row><row r=\"4\" hidden=\"1\"/>\
         <row r=\"5\"><c r=\"A5\"><v>1</v></c></row><row r=\"6\" hidden=\"1\"/></sheetData>"
    );

    let columns = RowSettings {
        rows: Lines::between(Axis::Column, 0, 1).unwrap(),
        ..hidden(0, 1)
    };
    for rows in [
        vec![hidden(3, 3), hidden(1, 1)],
        vec![hidden(0, 1), hidden(1, 2)],
        vec![columns],
    ] {
        let sheet = NewSheet {
            rows,
            ..plain_sheet()
        };
        let fault = write_sheet(&sheet, &[]).unwrap_err();
        assert_eq!(fault.kind(), ErrorKind::Sheet(SheetFault::RowOrder));
    }
}

fn hidden(first: u32, last: u32) -> RowSettings {
    RowSettings {
        rows: Lines::between(Axis::Row, first, last).unwrap(),
        height: None,
        style: None,
        is_hidden: true,
        outline_level: 0,
        is_collapsed: false,
    }
}

fn two_links() -> [Option<LinkedWorkbook>; 2] {
    let cell_of = |address: &str, value| LinkedCell {
        at: at(address),
        value,
    };
    [
        Some(LinkedWorkbook {
            address: "Budget%202024.xlsx".to_owned(),
            sheets: vec![
                LinkedSheet {
                    name: "Plan & <Co>".to_owned(),
                    cells: vec![
                        cell_of("A1", LinkedValue::Number(1e-10)),
                        cell_of("B1", LinkedValue::Text(" <a>".to_owned())),
                        cell_of("A3", LinkedValue::Bool(true)),
                        cell_of("C3", LinkedValue::Error(CellError::Na)),
                    ],
                    is_unread: false,
                },
                LinkedSheet {
                    name: "Empty".to_owned(),
                    cells: Vec::new(),
                    is_unread: true,
                },
            ],
            names: vec![
                LinkedName {
                    name: "Total".to_owned(),
                    sheet: None,
                    formula: "'Plan & <Co>'!$A$1".to_owned(),
                },
                LinkedName {
                    name: "Own".to_owned(),
                    sheet: Some(1),
                    formula: "5".to_owned(),
                },
            ],
        }),
        Some(LinkedWorkbook {
            address: "https://example.com/a?b=1&c=2".to_owned(),
            sheets: Vec::new(),
            names: Vec::new(),
        }),
    ]
}

#[test]
fn a_workbook_reads_back_with_its_sheets_names_and_links() {
    let name = |name: &str, sheet, formula: &str| DefinedName {
        name: name.to_owned(),
        sheet,
        formula: formula.to_owned(),
        is_hidden: sheet.is_some(),
        comment: sheet.map(|_| "a \"note\"".to_owned()),
    };
    let names = [
        name("Rate", None, "'A & B'!$A$1&\"<\""),
        name("Rate", Some(1), "5"),
        name("_xlnm.Print_Area", Some(0), "'A & B'!$A$1:$B$2"),
    ];
    let links = two_links();

    let sheets = [
        ("A & B", Visibility::Visible),
        ("Hidden", Visibility::Hidden),
        ("Deep", Visibility::VeryHidden),
    ];
    let new_sheets = sheets.map(|(name, visibility)| NewSheet {
        name: name.to_owned(),
        visibility,
        ..NewSheet::default()
    });
    let workbook = NewWorkbook {
        sheets: new_sheets.to_vec(),
        date_system: DateSystem::From1904,
        names: names.to_vec(),
        linked_workbooks: links.to_vec(),
        recalculates_on_open: true,
        ..NewWorkbook::default()
    };
    let read = open(write(workbook, &[&[], &[], &[]]).unwrap());

    let listed: Vec<_> = read
        .sheets()
        .iter()
        .map(|sheet| (sheet.name.as_str(), sheet.visibility))
        .collect();
    assert_eq!(listed, sheets);
    assert_eq!(read.date_system(), DateSystem::From1904);
    assert_eq!(read.names(), names);
    assert_eq!(read.linked_workbooks(), links);
    assert_eq!(kept_differently(read.problems()), []);
}

fn column(name: &str, total: Option<ColumnTotal>) -> TableColumn {
    TableColumn {
        name: name.to_owned(),
        calculated: None,
        total,
    }
}

/// The declaration is taken from the cells, because Excel refuses the workbook where a table says
/// something else.
#[test]
fn a_table_says_of_its_totals_row_what_the_cells_hold() {
    let own_formula = |text: &str, is_array| {
        Some(ColumnTotal::Formula(ColumnFormula {
            text: text.to_owned(),
            is_array,
        }))
    };
    let two = WrittenValue::Number(2.0);
    let total = |text| Some(WrittenFormula::Normal(text));
    let area = parse_area(b"A3").unwrap();
    let array = Some(WrittenFormula::Array { area, text: "X" });
    let cases = [
        (None, WrittenValue::Blank, None),
        (
            None,
            WrittenValue::TypedText("Total\n"),
            Some(ColumnTotal::Label("Total\n".to_owned())),
        ),
        (None, two, Some(ColumnTotal::Function(TotalFunction::Sum))),
        (
            total("SUBTOTAL(101,Sales[Net '[EUR']])"),
            two,
            Some(ColumnTotal::Function(TotalFunction::Average)),
        ),
        (
            total("SUBTOTAL(101,Sales[Other])"),
            two,
            own_formula("SUBTOTAL(101,Sales[Other])", false),
        ),
        (total("1&\"<\""), two, own_formula("1&\"<\"", false)),
        (array, two, own_formula("X", true)),
    ];

    for (written_formula, value, expected) in cases {
        let table = Table {
            sheet: 0,
            name: "Sales".to_owned(),
            area: parse_area(b"A1:A3").unwrap(),
            has_header_row: true,
            has_totals_row: true,
            is_filtered: false,
            columns: vec![column(
                "Net [EUR]",
                Some(ColumnTotal::Function(TotalFunction::Max)),
            )],
        };
        let cells = [
            cell("A1", WrittenValue::TypedText("Net [EUR]")),
            cell("A2", two),
            WrittenCell {
                formula: written_formula,
                ..cell("A3", value)
            },
        ];

        let tables = std::slice::from_ref(&table);
        let read = open(write_with_tables(tables, &plain_sheet(), &cells).unwrap());

        let expected_table = Table {
            columns: vec![column("Net [EUR]", expected)],
            ..table
        };
        assert_eq!(read.tables(), [expected_table]);
    }
}

#[test]
fn a_table_needs_its_column_names_in_the_cells() {
    let calculated = Some(ColumnFormula {
        text: "A2*2".to_owned(),
        is_array: false,
    });
    let table = Table {
        sheet: 0,
        name: "Sales".to_owned(),
        area: parse_area(b"A1:B2").unwrap(),
        has_header_row: true,
        has_totals_row: false,
        is_filtered: false,
        columns: vec![
            column("a\nb\tc \"<", None),
            TableColumn {
                calculated,
                ..column("_x000A_", None)
            },
        ],
    };
    let write_table = |cells: &[WrittenCell<'_>]| {
        write_with_tables(std::slice::from_ref(&table), &plain_sheet(), cells)
    };
    let first = cell("A1", WrittenValue::TypedText("a\nb\tc \"<"));
    let second = cell("B1", WrittenValue::TypedText("_x000A_"));

    let file = write_table(&[first, second]).unwrap();
    assert!(part(&file, "xl/tables/table1.xml").contains("name=\"a_x000A_b_x0009_c &quot;&lt;\""));
    assert_eq!(open(file).tables(), std::slice::from_ref(&table));

    let other = cell("B1", WrittenValue::TypedText("Other"));
    let number = cell("B1", WrittenValue::Number(1.0));
    for cells in [&[first][..], &[first, other], &[first, number]] {
        let fault = write_table(cells).unwrap_err();
        assert_eq!(fault.kind(), ErrorKind::Sheet(SheetFault::Table));
    }
}

#[test]
fn a_spill_brings_the_part_by_which_excel_knows_it() {
    let area = parse_area(b"A1:A2").unwrap();
    let spill = WrittenCell {
        formula: Some(WrittenFormula::Spilling {
            area,
            text: "_xlfn.SEQUENCE(2)",
        }),
        ..cell("A1", WrittenValue::Number(1.0))
    };
    let has_metadata = |cells: &[WrittenCell<'_>]| {
        let file = write_sheet(&plain_sheet(), cells).unwrap();
        let package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
        let mut names = package.part_names();
        names.any(|name| name == "xl/metadata.xml")
    };

    assert!(has_metadata(&[
        spill,
        cell("A2", WrittenValue::Number(2.0))
    ]));
    assert!(!has_metadata(&[cell("A2", WrittenValue::Number(2.0))]));
}
