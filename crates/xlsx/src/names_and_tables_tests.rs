use std::io::Cursor;

use sheetwrite_base::{CellError, CellPos, Col, Row};

use crate::workbook_tests::kept_differently;
use crate::{
    ColumnFormulas, DefinedName, ErrorKind, Limits, LinkedCell, LinkedName, LinkedSheet,
    LinkedValue, LinkedWorkbook, ObjectFormula, PackageWriter, Result, SheetFault, Target,
    WorkbookReader,
};
use sheetwrite_document::{from_json, ProblemCode};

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

fn formula(text: &str, is_array: bool) -> Option<ObjectFormula> {
    Some(ObjectFormula {
        text: text.to_owned(),
        is_array,
    })
}

#[test]
fn reads_a_table() {
    let workbook = Parts {
        table: "id=\"7\" name=\"x\" displayName=\"Sales\" ref=\"B2:E9\">\
                <autoFilter ref=\"B2:E9\"><filterColumn colId=\"1\"><top10 val=\"3\"/></filterColumn>\
                <filterColumn colId=\"1\"><top10 val=\"5\"/></filterColumn></autoFilter>\
                <sortState ref=\"B3:E9\"><sortCondition ref=\"D3:D9\" descending=\"1\"/></sortState>\
                <tableStyleInfo name=\"TableStyleMedium2\" showRowStripes=\"1\"/>\
                <tableColumns count=\"4\">\
                <tableColumn id=\"3\" name=\"Two_x000a_lines\" totalsRowLabel=\"All\"/>\
                <tableColumn name=\"Net\" totalsRowFunction=\"countNums\"/>\
                <tableColumn id=\"3\" name=\"Gross\" totalsRowFunction=\"custom\">\
                <calculatedColumnFormula>Sales[[#This Row],[Net]]*2</calculatedColumnFormula>\
                <totalsRowFormula array=\"1\">MAX(1,2)</totalsRowFormula></tableColumn>\
                <tableColumn id=\"4\" name=\"Note\" totalsRowFunction=\"median\"/></tableColumns>",
        ..Parts::default()
    }
    .open()
    .unwrap();

    // The second column has no number, and the third one that is taken.
    let expected = r#"{
        "id": "xlsx-table-7", "name": "Sales", "area": "B2:E9", "hadTotals": true,
        "columns": [
            {"id": "xlsx-table-7-column-3", "name": "Two\nlines", "hiddenTotal": {"label": "All"}},
            {"id": "xlsx-table-7-column-1", "name": "Net", "hiddenTotal": {"function": "countNums"}},
            {"id": "xlsx-table-7-column-2", "name": "Gross"},
            {"id": "xlsx-table-7-column-4", "name": "Note"}
        ],
        "style": {"name": "TableStyleMedium2", "rowStripes": true},
        "filter": {"columns": [
            {"columnId": "xlsx-table-7-column-1", "condition": {"top": {"count": 3}}}
        ]},
        "sortKeys": [
            {"columnId": "xlsx-table-7-column-2", "by": {"value": {}}, "isDescending": true}
        ]
    }"#;
    let [found] = workbook.tables() else {
        panic!("one table is in the file")
    };
    assert_eq!(found.table, from_json(expected).unwrap());
    assert_eq!((found.sheet, found.is_filtered), (0, true));
    assert_eq!(
        found.formulas[2],
        ColumnFormulas {
            calculated: formula("Sales[[#This Row],[Net]]*2", false),
            total: formula("MAX(1,2)", true),
        }
    );
    assert_eq!(problems(&workbook), [ProblemCode::UnknownTotal]);
}

/// The format allows it there, too; Excel writes it beside the filter.
#[test]
fn reads_the_sort_inside_the_filter_of_a_table() {
    let workbook = Parts {
        table: "id=\"1\" displayName=\"Sales\" ref=\"B2:C9\">\
                <autoFilter ref=\"B2:C9\"><sortState ref=\"B3:C9\">\
                <sortCondition ref=\"C3:C9\" descending=\"1\"/></sortState></autoFilter>\
                <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Item\"/>\
                <tableColumn id=\"2\" name=\"Net\"/></tableColumns>",
        ..Parts::default()
    }
    .open()
    .unwrap();

    let [found] = workbook.tables() else {
        panic!("one table is in the file")
    };
    let keys = found.table.sort_keys.as_ref().unwrap().as_slice();
    let shown: Vec<_> = keys
        .iter()
        .map(|key| (key.column_id.as_str(), key.is_descending))
        .collect();
    assert_eq!(shown, [("xlsx-table-1-column-2", true)]);
}

/// XML spells a truth value in two ways, and programs other than Excel use the words.
#[test]
fn a_table_says_in_any_spelling_whether_it_ever_had_totals() {
    for (attribute, expected) in [
        ("", true),
        ("totalsRowShown=\"1\"", true),
        ("totalsRowShown=\"true\"", true),
        ("totalsRowShown=\"0\"", false),
        ("totalsRowShown=\"false\"", false),
    ] {
        let table = format!(
            "displayName=\"T\" ref=\"A1:A2\" {attribute}>\
             <tableColumns><tableColumn name=\"a\"/></tableColumns>"
        );
        let workbook = Parts {
            table: &table,
            ..Parts::default()
        }
        .open()
        .unwrap();

        let had_totals: Vec<_> = workbook
            .tables()
            .iter()
            .map(|found| found.table.had_totals)
            .collect();
        assert_eq!(had_totals, [expected], "{attribute}");
        assert_eq!(problems(&workbook), [], "{attribute}");
    }
}

/// While the totals row is shown, its cells say what it holds, and a second answer could differ.
#[test]
fn a_shown_totals_row_leaves_its_totals_to_the_cells() {
    let workbook = Parts {
        table: "displayName=\"T\" ref=\"A1:B3\" totalsRowCount=\"1\"><tableColumns>\
                <tableColumn name=\"a\" totalsRowLabel=\"All\"/>\
                <tableColumn name=\"b\" totalsRowFunction=\"custom\">\
                <totalsRowFormula>1</totalsRowFormula></tableColumn></tableColumns>",
        ..Parts::default()
    }
    .open()
    .unwrap();

    let found = &workbook.tables()[0];
    let mut columns = found.table.columns.as_slice().iter();
    assert!(columns.all(|column| column.hidden_total.is_none()));
    assert_eq!(found.formulas, vec![ColumnFormulas::default(); 2]);
}

/// Excel opens none of these files. Here only the table is lost.
#[test]
fn a_table_that_cannot_be_used_does_not_stop_the_file() {
    let column = |name: &str| format!("<tableColumn name=\"{name}\"/>");
    let two = column("a") + &column("b");
    let taken = names("<definedName name=\"RATE\">5</definedName>");
    let unusable = "The table T can't be used here. Its cells were kept.";
    let empty = "The table T had no row for data, so its cells are an ordinary range now.";

    let usual = "displayName=\"T\" ref=\"A1:B3\"";
    let long = column(&"x".repeat(256));

    for (attributes, columns, message) in [
        (usual, column("a"), unusable),
        (usual, String::new(), unusable),
        (usual, column("a") + &column("A"), unusable),
        (usual, column("Æ") + &column("ae"), unusable),
        (usual, column("a") + &column(""), unusable),
        (usual, column("a") + "<tableColumn/>", unusable),
        (usual, column("a") + &long, unusable),
        (
            "displayName=\"T\" ref=\"A1:B3\" headerRowCount=\"2\"",
            two.clone(),
            unusable,
        ),
        (
            "displayName=\"T\" ref=\"A1:B3\" totalsRowCount=\"x\"",
            two.clone(),
            unusable,
        ),
        ("displayName=\"T\" ref=\"?\"", two.clone(), unusable),
        ("displayName=\"T\"", two.clone(), unusable),
        ("displayName=\"T\" ref=\"A1:B1\"", two.clone(), empty),
        (
            "displayName=\"T\" ref=\"A1:B2\" totalsRowCount=\"1\"",
            two.clone(),
            empty,
        ),
        (
            "displayName=\"Rate\" ref=\"A1:B3\"",
            two.clone(),
            "The table Rate can't be used here. Its cells were kept.",
        ),
        (
            "ref=\"A1:B3\"",
            two,
            "The table without a name can't be used here. Its cells were kept.",
        ),
    ] {
        let table = format!("{attributes}><tableColumns>{columns}</tableColumns>");
        let workbook = Parts {
            after_sheets: &taken,
            table: &table,
            ..Parts::default()
        }
        .open()
        .unwrap();

        assert!(workbook.tables().is_empty(), "{table}");
        let messages: Vec<_> = workbook
            .problems()
            .filter(|problem| problem.code == ProblemCode::TableNotLoaded)
            .map(|problem| problem.message.as_str())
            .collect();
        assert_eq!(messages, [message], "{table}");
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
               <cell r=\"C2\" t=\"str\"><v>x</v></cell><cell r=\"D2\" t=\"b\"><v>1</v></cell>\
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
    let twice = "<externalReferences><externalReference r:id=\"rId2\"/>\
                 <externalReference r:id=\"rId2\"/></externalReferences>";

    for (after_sheets, link) in [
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
