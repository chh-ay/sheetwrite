use std::io::Cursor;

use sheetwrite_base::{CellError, CellPos, Col, Row};

use crate::address::parse_area;
use crate::workbook_tests::kept_differently;
use crate::{
    ColumnFormula, ColumnTotal, DefinedName, ErrorKind, Limits, LinkedCell, LinkedName,
    LinkedSheet, LinkedValue, LinkedWorkbook, PackageWriter, Result, SheetFault, Table,
    TableColumn, Target, TotalFunction, WorkbookReader,
};
use sheetwrite_document::ProblemCode;

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const LINK_LIST: &str =
    "<externalReferences><externalReference r:id=\"rId2\"/></externalReferences>";

type MemoryWorkbook = WorkbookReader<Cursor<Vec<u8>>>;

/// The XML inside the parts of a workbook with one sheet.
#[derive(Clone, Copy, Default)]
struct Parts<'a> {
    after_sheets: &'a str,
    /// Attributes and content of a `<table>`, from after its namespace.
    table: &'a str,
    link: &'a str,
}

impl Parts<'_> {
    fn open(self) -> Result<MemoryWorkbook> {
        let part = |name: &str| Target::Part(name.to_owned());
        let office = |kind: &str| format!("{OFFICE}/{kind}");
        let xml = |root: &str, content: &str| {
            format!("<{root} xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\">{content}</{root}>")
        };

        let mut package = PackageWriter::new(Vec::new());
        package.relate(&office("officeDocument"), part("workbook.xml"))?;

        let mut workbook = package.start_part("workbook.xml", "")?;
        workbook.relate(&office("worksheet"), part("sheet.xml"))?;
        workbook.relate(&office("externalLink"), part("link.xml"))?;
        let sheets = "<sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"rId1\"/></sheets>";
        let listed = format!("{sheets}{}", self.after_sheets);
        workbook.write(xml("workbook", &listed).as_bytes())?;

        let mut sheet = workbook.finish()?.start_part("sheet.xml", "")?;
        if !self.table.is_empty() {
            sheet.relate(&office("table"), part("table.xml"))?;
        }
        sheet.write(xml("worksheet", "").as_bytes())?;

        let mut table = sheet.finish()?.start_part("table.xml", "")?;
        table.write(format!("<table xmlns=\"{MAIN}\" {}</table>", self.table).as_bytes())?;

        let mut link = table.finish()?.start_part("link.xml", "")?;
        let file = Target::External("Budget%202024.xlsx".to_owned());
        link.relate(&office("externalLinkPath"), file)?;
        link.write(xml("externalLink", self.link).as_bytes())?;

        let bytes = link.finish()?.finish()?;
        WorkbookReader::open(Cursor::new(bytes), &Limits::default())
    }

    fn fault(self) -> ErrorKind {
        self.open().unwrap_err().kind()
    }
}

fn problems(workbook: &MemoryWorkbook) -> Vec<ProblemCode> {
    kept_differently(workbook.problems())
}

fn names(list: &str) -> String {
    format!("<definedNames>{list}</definedNames>")
}

fn defined(name: &str, formula: &str) -> DefinedName {
    DefinedName {
        name: name.to_owned(),
        sheet: None,
        formula: formula.to_owned(),
        is_hidden: false,
        comment: None,
    }
}

/// Excel keeps the last of two names, and one that looks like a cell.
#[test]
fn reads_names() {
    let listed = names(
        "<definedName name=\"Rate\">5</definedName>\
         <definedName name=\"rate\" localSheetId=\"0\" hidden=\"1\" comment=\"a &amp; b\">A!$B$1&amp;\"x\"</definedName>\
         <definedName name=\"A1\">7</definedName><definedName name=\"RATE\">6</definedName>",
    );
    let workbook = Parts {
        after_sheets: &listed,
        ..Parts::default()
    }
    .open()
    .unwrap();

    let on_sheet = DefinedName {
        sheet: Some(0),
        is_hidden: true,
        comment: Some("a & b".to_owned()),
        ..defined("rate", "A!$B$1&\"x\"")
    };
    assert_eq!(
        workbook.names(),
        [defined("RATE", "6"), on_sheet, defined("A1", "7")]
    );
}

#[test]
fn reports_names_that_stand_for_macros() {
    for attribute in ["function", "vbProcedure", "xlm"] {
        let listed = names(&format!(
            "<definedName name=\"Run\" {attribute}=\"1\">#REF!</definedName>"
        ));
        let workbook = Parts {
            after_sheets: &listed,
            ..Parts::default()
        }
        .open()
        .unwrap();

        assert_eq!(workbook.names(), [defined("Run", "#REF!")]);
        assert_eq!(problems(&workbook), [ProblemCode::MacroName], "{attribute}");
    }
}

#[test]
fn a_name_with_a_sharp_s_is_the_same_as_with_two() {
    let listed = names(
        "<definedName name=\"Maße\">5</definedName><definedName name=\"MASSE\">6</definedName>",
    );
    let workbook = Parts {
        after_sheets: &listed,
        ..Parts::default()
    }
    .open()
    .unwrap();

    assert_eq!(workbook.names(), [defined("MASSE", "6")]);
}

/// Excel opens none of these.
#[test]
fn refuses_names_that_lead_nowhere() {
    for name in [
        "<definedName name=\"Lost\" localSheetId=\"1\">6</definedName>",
        "<definedName name=\"Void\"></definedName>",
        "<definedName>6</definedName>",
    ] {
        let listed = names(name);
        let parts = Parts {
            after_sheets: &listed,
            ..Parts::default()
        };
        assert_eq!(parts.fault(), ErrorKind::Sheet(SheetFault::Name), "{name}");
    }
}

#[test]
fn reads_a_table() {
    let workbook = Parts {
        table: "id=\"1\" name=\"x\" displayName=\"Sales\" ref=\"B2:E9\" totalsRowCount=\"1\">\
                <autoFilter ref=\"B2:E8\"/><tableColumns count=\"4\">\
                <tableColumn id=\"1\" name=\"Two_x000a_lines\" totalsRowLabel=\"All\"/>\
                <tableColumn id=\"2\" name=\"Net\" totalsRowFunction=\"countNums\"/>\
                <tableColumn id=\"3\" name=\"Gross\" totalsRowFunction=\"custom\">\
                <calculatedColumnFormula>Sales[[#This Row],[Net]]*2</calculatedColumnFormula>\
                <totalsRowFormula array=\"1\">MAX(1,2)</totalsRowFormula></tableColumn>\
                <tableColumn id=\"4\" name=\"Note\" totalsRowFunction=\"median\"/></tableColumns>",
        ..Parts::default()
    }
    .open()
    .unwrap();

    let column = |name: &str, total| TableColumn {
        name: name.to_owned(),
        calculated: None,
        total,
    };
    let formula = |text: &str, is_array| ColumnFormula {
        text: text.to_owned(),
        is_array,
    };
    let table = Table {
        sheet: 0,
        name: "Sales".to_owned(),
        area: parse_area(b"B2:E9").unwrap(),
        has_header_row: true,
        has_totals_row: true,
        is_filtered: false,
        columns: vec![
            column("Two\nlines", Some(ColumnTotal::Label("All".to_owned()))),
            column(
                "Net",
                Some(ColumnTotal::Function(TotalFunction::CountNumbers)),
            ),
            TableColumn {
                calculated: Some(formula("Sales[[#This Row],[Net]]*2", false)),
                ..column(
                    "Gross",
                    Some(ColumnTotal::Formula(formula("MAX(1,2)", true))),
                )
            },
            column("Note", None),
        ],
    };
    assert_eq!(workbook.tables(), [table]);
    assert_eq!(problems(&workbook), [ProblemCode::UnknownTotal]);
}

/// Excel opens none of these.
#[test]
fn refuses_tables_that_do_not_fit() {
    let two = "<tableColumn name=\"a\"/><tableColumn name=\"b\"/>";

    for (attributes, columns) in [
        ("ref=\"A1:B3\"", "<tableColumn name=\"a\"/>"),
        (
            "ref=\"A1:B3\"",
            "<tableColumn name=\"a\"/><tableColumn name=\"A\"/>",
        ),
        ("ref=\"A1:B3\" headerRowCount=\"2\"", two),
        ("ref=\"?\"", two),
        ("", two),
    ] {
        let table =
            format!("displayName=\"T\" {attributes}><tableColumns>{columns}</tableColumns>");
        let parts = Parts {
            table: &table,
            ..Parts::default()
        };
        assert_eq!(
            parts.fault(),
            ErrorKind::Sheet(SheetFault::Table),
            "{table}"
        );
    }
}

/// Excel opens none of these. Case makes no difference.
#[test]
fn refuses_a_table_without_a_name_of_its_own() {
    let taken = names("<definedName name=\"RATE\">5</definedName>");

    for (name, after_sheets) in [("", ""), ("Rate", taken.as_str())] {
        let table = format!(
            "displayName=\"{name}\" ref=\"A1:A3\"><tableColumns><tableColumn name=\"a\"/></tableColumns>"
        );
        let parts = Parts {
            after_sheets,
            table: &table,
            ..Parts::default()
        };
        assert_eq!(parts.fault(), ErrorKind::Sheet(SheetFault::Table), "{name}");
    }
}

#[test]
fn reads_a_linked_workbook() {
    let workbook = Parts {
        after_sheets: LINK_LIST,
        link: "<externalBook r:id=\"rId1\"><sheetNames><sheetName val=\"Q &amp; A\"/>\
               <sheetName val=\"Unread\"/><sheetName val=\"Unlisted\"/></sheetNames>\
               <definedNames><definedName name=\"Rate\" refersTo=\"='Q'!$A$1\"/></definedNames>\
               <sheetDataSet><sheetData sheetId=\"0\"><row r=\"2\"><cell r=\"B2\"><v>7.5</v></cell>\
               <cell r=\"C2\" t=\"str\"><v>x</v></cell><cell r=\"D2\" t=\"b\"><v>TRUE</v></cell>\
               <cell r=\"E2\" t=\"e\"><v>#N/A</v></cell><cell r=\"F2\"/></row></sheetData>\
               <sheetData sheetId=\"1\" refreshError=\"1\"/></sheetDataSet></externalBook>",
        ..Parts::default()
    }
    .open()
    .unwrap();

    let cell = |column, value| LinkedCell {
        at: CellPos {
            row: Row::new(1).unwrap(),
            col: Col::new(column).unwrap(),
        },
        value,
    };
    let linked = LinkedWorkbook {
        address: "Budget%202024.xlsx".to_owned(),
        sheets: vec![
            LinkedSheet {
                name: "Q & A".to_owned(),
                cells: vec![
                    cell(1, LinkedValue::Number(7.5)),
                    cell(2, LinkedValue::Text("x".to_owned())),
                    cell(3, LinkedValue::Bool(true)),
                    cell(4, LinkedValue::Error(CellError::Na)),
                ],
                is_unread: false,
            },
            LinkedSheet {
                name: "Unread".to_owned(),
                cells: Vec::new(),
                is_unread: true,
            },
            LinkedSheet {
                name: "Unlisted".to_owned(),
                cells: Vec::new(),
                is_unread: true,
            },
        ],
        names: vec![LinkedName {
            name: "Rate".to_owned(),
            sheet: None,
            formula: "'Q'!$A$1".to_owned(),
        }],
    };
    assert_eq!(workbook.linked_workbooks(), [Some(linked)]);

    assert_eq!(problems(&workbook), []);
}

/// Formulas count the links, so one to a running program keeps its place.
#[test]
fn a_link_to_a_program_is_no_workbook() {
    let workbook = Parts {
        after_sheets: LINK_LIST,
        link: "<ddeLink ddeService=\"x\" ddeTopic=\"y\"><ddeItems/></ddeLink>",
        ..Parts::default()
    }
    .open()
    .unwrap();

    assert_eq!(workbook.linked_workbooks(), [None]);
    assert_eq!(problems(&workbook), [ProblemCode::ProgramLink]);
}

#[test]
fn refuses_links_that_lead_nowhere() {
    let book = |id: &str, cell: &str| {
        format!(
            "<externalBook r:id=\"{id}\"><sheetNames><sheetName val=\"S\"/></sheetNames>\
             <sheetDataSet><sheetData sheetId=\"0\"><row>{cell}</row></sheetData></sheetDataSet>\
             </externalBook>"
        )
    };
    let two_books = "<externalBook r:id=\"rId1\"/><externalBook r:id=\"rId1\"/>".to_owned();
    // Without its sheet, the name would stand for the whole workbook.
    let name_of_no_sheet = "<externalBook r:id=\"rId1\"><definedNames>\
                            <definedName name=\"N\" refersTo=\"=S!$A$1\" sheetId=\"x\"/>\
                            </definedNames></externalBook>"
        .to_owned();
    let twice = "<externalReferences><externalReference r:id=\"rId2\"/>\
                 <externalReference r:id=\"rId2\"/></externalReferences>";

    for (after_sheets, link) in [
        (LINK_LIST, name_of_no_sheet),
        (LINK_LIST, book("rId9", "")),
        (LINK_LIST, book("rId1", "<cell r=\"?\"/>")),
        (twice, book("rId1", "")),
        (LINK_LIST, two_books),
    ] {
        let parts = Parts {
            after_sheets,
            link: &link,
            ..Parts::default()
        };
        assert_eq!(parts.fault(), ErrorKind::Sheet(SheetFault::Link), "{link}");
    }

    let sheet_as_link = Parts {
        after_sheets: "<externalReferences><externalReference r:id=\"rId1\"/></externalReferences>",
        ..Parts::default()
    };
    assert_eq!(sheet_as_link.fault(), ErrorKind::Sheet(SheetFault::Link));
}
