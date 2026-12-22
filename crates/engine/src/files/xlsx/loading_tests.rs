use std::fmt::Write as _;
use std::io::Cursor;

use sheetwrite_xlsx::{Limits, PackageWriter, Target};

use super::{AttachedWorkbook, ImportError, ImportOptions, LoadProblem, LoadedWorkbook};
use crate::cells::{payload_num, payload_str_id};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::LoadRefusal;
use crate::store::CellStore;
use crate::types::{FormulaError, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER, KIND_STRING};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// One sheet in a workbook with two cell formats.
fn write_styled(rows: &str) -> Vec<u8> {
    write_workbook_with(
        &[rows],
        &Extras {
            formats: "<cellXfs count=\"2\"><xf/><xf numFmtId=\"9\"/></cellXfs>",
            ..Extras::default()
        },
    )
}

#[derive(Default)]
struct Extras<'a> {
    formats: &'a str,
    /// What every sheet has after its cells.
    after_cells: &'a str,
    names: &'a str,
    /// A table of the first sheet.
    table: Option<&'a str>,
    /// The content of a link to `Budget 2024.xlsx`.
    link: Option<&'a str>,
}

/// A workbook of sheets named `Sheet1`, `Sheet2` and so on, from the rows of each.
fn write_workbook(sheets: &[&str]) -> Vec<u8> {
    write_workbook_with(sheets, &Extras::default())
}

fn write_workbook_with(sheets: &[&str], extras: &Extras<'_>) -> Vec<u8> {
    let mut package = PackageWriter::new(Vec::new());
    let main = Target::Part("xl/workbook.xml".to_owned());
    package
        .relate(&format!("{OFFICE}/officeDocument"), main)
        .unwrap();

    let mut list = String::new();
    let mut part = package.start_part("xl/workbook.xml", "").unwrap();
    for index in 1..=sheets.len() {
        let target = Target::Part(format!("xl/sheet{index}.xml"));
        let id = part.relate(&format!("{OFFICE}/worksheet"), target).unwrap();
        write!(
            list,
            "<sheet name=\"Sheet{index}\" sheetId=\"{index}\" r:id=\"{id}\"/>"
        )
        .unwrap();
    }

    let has_formats = !extras.formats.is_empty();
    if has_formats {
        let target = Target::Part("xl/styles.xml".to_owned());
        part.relate(&format!("{OFFICE}/styles"), target).unwrap();
    }

    let mut links = String::new();
    if extras.link.is_some() {
        let target = Target::Part("xl/link.xml".to_owned());
        let id = part
            .relate(&format!("{OFFICE}/externalLink"), target)
            .unwrap();
        links =
            format!("<externalReferences><externalReference r:id=\"{id}\"/></externalReferences>");
    }

    let names = extras.names;
    let workbook = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\"><sheets>{list}</sheets>{links}\
         <definedNames>{names}</definedNames></workbook>"
    );
    part.write(workbook.as_bytes()).unwrap();
    let mut package = part.finish().unwrap();

    for (index, rows) in (1..).zip(sheets) {
        let mut part = package
            .start_part(&format!("xl/sheet{index}.xml"), "")
            .unwrap();
        let mut tables = String::new();
        if index == 1 && extras.table.is_some() {
            let target = Target::Part("xl/table.xml".to_owned());
            let id = part.relate(&format!("{OFFICE}/table"), target).unwrap();
            tables = format!("<tableParts count=\"1\"><tablePart r:id=\"{id}\"/></tableParts>");
        }

        let sheet = format!(
            "<worksheet xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\"><sheetData>{rows}</sheetData>\
             {}{tables}</worksheet>",
            extras.after_cells
        );
        part.write(sheet.as_bytes()).unwrap();
        package = part.finish().unwrap();
    }

    if has_formats {
        let mut part = package.start_part("xl/styles.xml", "").unwrap();
        let formats = extras.formats;
        let styles = format!("<styleSheet xmlns=\"{MAIN}\">{formats}</styleSheet>");
        part.write(styles.as_bytes()).unwrap();
        package = part.finish().unwrap();
    }

    if let Some(table) = extras.table {
        let mut part = package.start_part("xl/table.xml", "").unwrap();
        part.write(table.as_bytes()).unwrap();
        package = part.finish().unwrap();
    }

    if let Some(link) = extras.link {
        let mut part = package.start_part("xl/link.xml", "").unwrap();
        let address = Target::External("file:///C:\\Files\\Budget%202024.xlsx".to_owned());
        let id = part
            .relate(&format!("{OFFICE}/externalLinkPath"), address)
            .unwrap();
        let book = format!(
            "<externalLink xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\">\
             <externalBook r:id=\"{id}\">{link}</externalBook></externalLink>"
        );
        part.write(book.as_bytes()).unwrap();
        package = part.finish().unwrap();
    }

    package.finish().unwrap()
}

fn read(file: Vec<u8>, cells_max: usize) -> Result<LoadedWorkbook, ImportError> {
    let options = ImportOptions {
        cells_max,
        limits: Limits::default(),
    };
    LoadedWorkbook::read(Cursor::new(file), &options)
}

fn load(file: Vec<u8>) -> (CellStore, AttachedWorkbook) {
    let workbook = read(file, 1_000_000).expect("the workbook is sound");
    let mut store = CellStore::new();
    let attached = workbook.attach(&mut store, &[]).expect("the cells fit");
    (store, attached)
}

fn load_sheets(sheets: &[&str]) -> (CellStore, Vec<u32>) {
    let (store, attached) = load(write_workbook(sheets));
    assert_eq!(attached.problems, []);
    (store, attached.sheets)
}

fn shown(store: &CellStore, sheet: u32, row: usize, column: usize) -> String {
    let data = &store.sheets[SheetHandle::from_raw(sheet)];
    let (kind, payload) = data.resolved_cell(row, column, &store.formula_slots);
    match kind {
        KIND_EMPTY => String::new(),
        KIND_NUMBER => payload_num(payload).to_string(),
        KIND_STRING => store
            .strings
            .get(payload_str_id(payload))
            .unwrap()
            .to_owned(),
        KIND_BOOL => (payload_num(payload) != 0.0).to_string(),
        KIND_ERROR => FormulaError::from_calculated_or_value_error(payload)
            .shown_text()
            .to_owned(),
        other => panic!("unexpected kind {other}"),
    }
}

fn formula(store: &CellStore, sheet: u32, row: usize, column: usize) -> Option<String> {
    store.formula_source(sheet, row, column)
}

#[test]
fn loads_values_of_every_kind() {
    let (store, sheets) = load_sheets(&["<row r=\"2\"><c r=\"B2\"><v>1.5</v></c>\
         <c r=\"C2\" t=\"str\"><v>text</v></c><c r=\"D2\" t=\"b\"><v>1</v></c>\
         <c r=\"E2\" t=\"e\"><v>#DIV/0!</v></c></row>"]);

    let row: Vec<String> = (0..5)
        .map(|column| shown(&store, sheets[0], 1, column))
        .collect();
    assert_eq!(row, ["", "1.5", "text", "true", "#DIV/0!"]);
}

#[test]
fn calculates_instead_of_trusting_the_saved_result() {
    let (store, sheets) = load_sheets(&[
        "<row r=\"1\"><c r=\"A1\"><v>20</v></c><c r=\"B1\"><f>A1*2</f><v>7</v></c></row>",
    ]);

    assert_eq!(shown(&store, sheets[0], 0, 1), "40");
    assert_eq!(formula(&store, sheets[0], 0, 1).as_deref(), Some("=A1*2"));
}

#[test]
fn copies_a_shared_formula_to_its_cells() {
    let (store, sheets) = load_sheets(&["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
         <c r=\"B1\"><f t=\"shared\" si=\"0\" ref=\"B1:B2\">A1*$A$1+10</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>5</v></c><c r=\"B2\"><f t=\"shared\" si=\"0\"/></c></row>"]);

    assert_eq!(
        formula(&store, sheets[0], 1, 1).as_deref(),
        Some("=A2*$A$1+10")
    );
    assert_eq!(shown(&store, sheets[0], 1, 1), "15");
}

#[test]
fn a_shared_formula_that_leaves_the_sheet_loses_only_that_reference() {
    let (store, sheets) = load_sheets(&["<row r=\"2\"><c r=\"A2\">\
         <f t=\"shared\" si=\"0\" ref=\"A1:A2\">B1+C2</f></c></row>\
         <row r=\"3\"><c r=\"B3\"><f t=\"shared\" si=\"1\" ref=\"A3:B3\">A3+C3</f></c></row>\
         <row r=\"4\"><c r=\"A4\"><f t=\"shared\" si=\"1\"/></c></row>"]);

    assert_eq!(
        formula(&store, sheets[0], 3, 0).as_deref(),
        Some("=#REF!+B4")
    );
}

#[test]
fn keeps_the_value_of_a_shared_formula_whose_first_cell_is_missing() {
    let (store, sheets) =
        load_sheets(&["<row r=\"1\"><c r=\"A1\"><f t=\"shared\" si=\"3\"/><v>8</v></c></row>"]);

    assert_eq!(shown(&store, sheets[0], 0, 0), "8");
    assert_eq!(formula(&store, sheets[0], 0, 0), None);
}

#[test]
fn a_formula_reads_a_sheet_that_comes_later() {
    let (store, sheets) = load_sheets(&[
        "<row r=\"1\"><c r=\"A1\"><f>Sheet2!A1+1</f></c></row>",
        "<row r=\"1\"><c r=\"A1\"><v>41</v></c></row>",
    ]);

    assert_eq!(shown(&store, sheets[0], 0, 0), "42");
}

#[test]
fn a_circular_formula_keeps_what_the_file_saved() {
    let (store, sheets) = load_sheets(&["<row r=\"1\"><c r=\"A1\"><f>B1+1</f><v>3</v></c>\
         <c r=\"B1\"><f>A1+1</f><v>4</v></c></row>"]);

    assert_eq!(shown(&store, sheets[0], 0, 0), "3");
    assert_eq!(shown(&store, sheets[0], 0, 1), "4");
}

#[test]
fn only_a_plain_formula_reads_one_cell_of_a_range() {
    let (store, sheets) = load_sheets(&["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
         <c r=\"C1\"><f>A1:A2</f></c>\
         <c r=\"D1\" cm=\"1\"><f t=\"array\" ref=\"D1:D2\">A1:A2</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"D2\"><v>99</v></c></row>"]);

    assert_eq!(formula(&store, sheets[0], 0, 2).as_deref(), Some("=@A1:A2"));
    assert_eq!(formula(&store, sheets[0], 0, 3).as_deref(), Some("=A1:A2"));
    assert_eq!(shown(&store, sheets[0], 1, 2), "");
    assert_eq!(shown(&store, sheets[0], 1, 3), "2");
}

#[test]
fn an_array_formula_of_old_excel_calculates_whole_ranges() {
    let (store, sheets) = load_sheets(&["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
         <c r=\"B1\"><v>3</v></c>\
         <c r=\"C1\"><f t=\"array\" ref=\"C1\">SUM(A1:A2*B1:B2)</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><v>4</v></c></row>"]);

    assert_eq!(shown(&store, sheets[0], 0, 2), "11");
}

#[test]
fn cells_past_the_last_one_are_blank() {
    let (store, sheets) = load_sheets(&[
        "<row r=\"1\"><c r=\"A1\"><f>Sheet2!D40+1</f></c>\
         <c r=\"B1\"><f>SUM(Sheet2!A5:A1048576)+SUM(Sheet2!9:9)</f></c>\
         <c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1:C3\">SEQUENCE(3)</f></c></row>",
        "<row r=\"1\"><c r=\"A1\"><v>5</v></c></row>",
    ]);

    assert_eq!(shown(&store, sheets[0], 0, 0), "1");
    assert_eq!(shown(&store, sheets[0], 0, 1), "0");
    assert_eq!(shown(&store, sheets[0], 2, 2), "3");
    let cells = &store.sheets[SheetHandle::from_raw(sheets[1])].cells;
    assert_eq!((cells.row_count(), cells.n_cols()), (40, 4));
}

#[test]
fn subtotals_leave_out_hidden_rows() {
    let (store, sheets) = load_sheets(&["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
         <c r=\"B1\"><f>SUBTOTAL(109,A1:A5)</f></c><c r=\"C1\"><f>SUBTOTAL(9,A1:A5)</f></c></row>\
         <row r=\"2\" hidden=\"1\"><c r=\"A2\"><v>2</v></c></row>\
         <row r=\"3\" ht=\"0\" customHeight=\"1\"><c r=\"A3\"><v>4</v></c></row>\
         <row r=\"5\"><c r=\"A5\"><v>8</v></c></row>\
         <row r=\"900\" hidden=\"1\"/>"]);

    assert_eq!(shown(&store, sheets[0], 0, 1), "9");
    assert_eq!(shown(&store, sheets[0], 0, 2), "15");
}

#[test]
fn every_subtotal_leaves_out_filtered_rows() {
    let rows = "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c>\
         <c r=\"C1\"><f>SUBTOTAL(9,A2:A5)</f></c><c r=\"D1\"><f>SUBTOTAL(109,A2:A5)</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>1</v></c></row>\
         <row r=\"3\" hidden=\"1\"><c r=\"A3\"><v>2</v></c></row>\
         <row r=\"4\"><c r=\"A4\"><v>4</v></c></row>\
         <row r=\"5\" hidden=\"1\"><c r=\"A5\"><v>8</v></c></row>";
    let condition =
        "<filterColumn colId=\"0\"><filters><filter val=\"1\"/></filters></filterColumn>";
    let only_a_button = "<filterColumn colId=\"0\" hiddenButton=\"1\"/>";

    for (columns, expected) in [(condition, ["13", "5"]), (only_a_button, ["15", "5"])] {
        let table = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"A1:A4\">\
             <autoFilter ref=\"A1:A4\">{columns}</autoFilter><tableColumns count=\"1\">\
             <tableColumn id=\"1\" name=\"Price\"/></tableColumns></table>"
        );
        let filter = format!("<autoFilter ref=\"A1:A4\">{columns}</autoFilter>");
        let on_table = Extras {
            table: Some(&table),
            ..Extras::default()
        };
        let on_sheet = Extras {
            after_cells: &filter,
            ..Extras::default()
        };

        for extras in [on_table, on_sheet] {
            let (store, attached) = load(write_workbook_with(&[rows], &extras));
            let sheet = attached.sheets[0];
            let totals = [2, 3].map(|column| shown(&store, sheet, 0, column));
            assert_eq!(totals, expected);
        }
    }
}

#[test]
fn a_formula_without_a_saved_result_keeps_its_format() {
    let (store, sheets) = load(write_styled(
        "<row r=\"1\"><c r=\"A1\" s=\"1\"><f>1+1</f></c><c r=\"B1\" s=\"1\"><v>2</v></c></row>",
    ));

    for column in 0..2 {
        assert_eq!(store.get_cell(sheets.sheets[0], 0, column).style(), 1);
    }
}

#[test]
fn refuses_a_sheet_that_is_too_large() {
    let first = "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>";
    let far_cells = [
        "<row r=\"900\"><c r=\"Z900\"><v>1</v></c></row>",
        "<row r=\"900\"><c r=\"Z900\"><f>1+1</f></c></row>",
    ];

    for far in far_cells {
        let refused = read(write_workbook(&[first, far]), 1000).unwrap_err();
        let ImportError::Sheet(name, LoadRefusal::TooManyCells) = refused else {
            panic!("unexpected {refused:?}");
        };
        assert_eq!(name, "Sheet2");
    }
}

#[test]
fn formulas_use_the_names_of_the_file() {
    let names = "<definedName name=\"Rate\">Sheet2!$A$1</definedName>\
         <definedName name=\"Doubled\">Rate*2</definedName>\
         <definedName name=\"Own\" localSheetId=\"1\">Sheet1!$A$1</definedName>";
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><f>Rate+1</f></c><c r=\"B1\"><f>Doubled</f></c>\
             <c r=\"C1\"><f>Own</f></c></row>",
            "<row r=\"1\"><c r=\"A1\"><v>4</v></c><c r=\"B1\"><f>Own</f></c></row>",
        ],
        &Extras {
            names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(attached.problems, []);
    let first: Vec<String> = (0..3)
        .map(|column| shown(&store, attached.sheets[0], 0, column))
        .collect();
    assert_eq!(first, ["5", "8", "#NAME?"]);
    assert_eq!(shown(&store, attached.sheets[1], 0, 1), "5");
}

#[test]
fn reports_only_the_names_that_are_lost() {
    let names = "<definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">Sheet1!$A$1:$A$900\
         </definedName><definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"0\" hidden=\"1\">\
         Sheet1!$A$1</definedName><definedName name=\"_xlnm.Criteria\" localSheetId=\"0\">\
         Sheet1!$A$1</definedName>";
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>4</v></c></row>"],
        &Extras {
            names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(
        attached.problems,
        [LoadProblem::Name("_xlnm.Criteria".to_owned())]
    );
    let sheet = attached.sheets[0];
    let area = store.named_formula_source("Print_Area", sheet as i32);
    assert_eq!(area.as_deref(), Some("=Sheet1!$A$1:$A$900"));
    assert_eq!(
        store.sheets[SheetHandle::from_raw(sheet)].cells.row_count(),
        1
    );
}

#[test]
fn formulas_read_a_table() {
    let table = format!(
        "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"A1:B3\">\
         <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Price\"/>\
         <tableColumn id=\"2\" name=\"Twice\"/></tableColumns></table>"
    );
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c>\
             <c r=\"B1\" t=\"str\"><v>Twice</v></c><c r=\"D1\"><f>SUM(Sales[Price])</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>3</v></c>\
             <c r=\"B2\"><f>Sales[[#This Row],[Price]]*2</f></c></row>\
             <row r=\"3\"><c r=\"A3\"><v>4</v></c></row>"],
        &Extras {
            table: Some(&table),
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(attached.problems, []);
    let sheet = attached.sheets[0];
    assert_eq!(shown(&store, sheet, 0, 3), "7");
    assert_eq!(shown(&store, sheet, 1, 1), "6");
    assert_eq!(
        formula(&store, sheet, 1, 1).as_deref(),
        Some("=Sales[@Price]*2")
    );
}

#[test]
fn formulas_read_what_a_linked_workbook_had_last() {
    let link = "<sheetNames><sheetName val=\"Annual\"/><sheetName val=\"Far\"/></sheetNames>\
         <definedNames><definedName name=\"Total\" refersTo=\"=Annual!$C$10\"/></definedNames>\
         <sheetDataSet><sheetData sheetId=\"0\"><row r=\"10\"><cell r=\"C10\"><v>12</v></cell></row>\
         </sheetData><sheetData sheetId=\"1\"><row r=\"1048576\"><cell r=\"XFD1048576\"><v>1</v>\
         </cell></row></sheetData></sheetDataSet>";
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><f>[1]Annual!C10*2</f><v>1</v></c>\
           <c r=\"B1\"><f>[1]!Total+1</f><v>1</v></c></row>",
        ],
        &Extras {
            link: Some(link),
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(
        formula(&store, sheet, 0, 0).as_deref(),
        Some("='[Budget 2024.xlsx]Annual'!C10*2")
    );
    assert_eq!(shown(&store, sheet, 0, 0), "24");
    assert_eq!(
        formula(&store, sheet, 0, 1).as_deref(),
        Some("='Budget 2024.xlsx'!Total+1")
    );
    assert_eq!(shown(&store, sheet, 0, 1), "13");
    assert_eq!(
        attached.problems,
        [LoadProblem::LinkedValues(
            "[Budget 2024.xlsx]Far".to_owned()
        )]
    );
}
