//! A sheet goes into a file and comes back through the import.

use std::io::Cursor;

use sheetwrite_document::{FileProblems, ProblemCode};
use sheetwrite_xlsx::{Limits, NewSheet, NewWorkbook, PackageReader};

use super::export::{
    HostSpelling, ReplacedCell, ReplacedValue, SheetExport, SheetOptions, SheetWriter,
    WorkbookCells,
};
use super::loading_tests::{formula, load, problems, shown};
use super::test_workbook::{write_workbook, write_workbook_with, Extras, MAIN};
use crate::sheet_handle::SheetHandle;
use crate::store::{pivot_tests, CellStore};

/// Knows one other workbook.
struct Host;

impl HostSpelling for Host {
    fn spell(&mut self, formula: &str) -> Option<String> {
        formula
            .contains("[Budget.xlsx]")
            .then(|| formula.replace("[Budget.xlsx]", "[1]"))
    }
}

struct Exported {
    file: Vec<u8>,
    problems: FileProblems,
}

fn started_sheet() -> SheetWriter<Vec<u8>> {
    let mut formats = sheetwrite_xlsx::NewFormats::default();
    let mut bold = sheetwrite_document::Style::default();
    bold.font.bold = Some(true);
    let mut italic = sheetwrite_document::Style::default();
    italic.font.italic = Some(true);
    assert_eq!(
        [bold, italic].map(|format| formats.place_of(format)),
        [1, 2]
    );
    let workbook = NewWorkbook {
        sheets: vec![NewSheet {
            name: "Sheet1".to_owned(),
            ..NewSheet::default()
        }],
        formats,
        ..NewWorkbook::default()
    };
    workbook
        .write_to(Vec::new())
        .unwrap()
        .start_sheet()
        .unwrap()
}

/// Every style of the sheet has a format in the file, here the first one.
pub(super) fn plain_options(cells: &WorkbookCells, store: &CellStore, sheet: u32) -> SheetOptions {
    let styles = cells.column_styles(store, sheet).into_iter();
    SheetOptions {
        formats: styles.map(|style| (style, 0)).collect(),
        ..SheetOptions::default()
    }
}

fn export(store: &mut CellStore, sheet: u32, mut options: SheetOptions, slice: usize) -> Exported {
    let mut writer = started_sheet();
    let mut cells = WorkbookCells::start(store);
    for (style, plain) in plain_options(&cells, store, sheet).formats {
        options.formats.entry(style).or_insert(plain);
    }

    let mut export = SheetExport::new(sheet, options);
    while export
        .rows(store, &mut writer, &mut Host)
        .write(&mut cells, slice)
        .unwrap()
    {}

    Exported {
        file: writer.finish().unwrap().finish().unwrap(),
        problems: export.into_problems(),
    }
}

fn sheet_xml(file: &[u8]) -> String {
    let mut package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut part = package.part("xl/worksheets/sheet1.xml").unwrap();
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        match sheetwrite_xlsx::Input::read(&mut part, &mut chunk).unwrap() {
            0 => return String::from_utf8(bytes).unwrap(),
            count => bytes.extend_from_slice(&chunk[..count]),
        }
    }
}

pub(crate) fn saved_sheet(store: &mut CellStore, sheet: u32) -> String {
    sheet_xml(&export(store, sheet, SheetOptions::default(), 5).file)
}

/// The sheet as it is after saving and opening again in a workbook with the same `names`.
fn saved_and_opened(store: &mut CellStore, sheet: u32, names: &str) -> (CellStore, u32) {
    let xml = saved_sheet(store, sheet);
    let (_, from_rows) = xml.split_once("<sheetData>").unwrap();
    let (rows, _) = from_rows.split_once("</sheetData>").unwrap();
    let extras = Extras {
        names,
        ..Extras::default()
    };

    let (opened, attached) = load(write_workbook_with(&[rows], &extras));
    (opened, attached.sheets[0])
}

/// The table `Total` gets the name of the formula's variable.
#[test]
fn a_table_called_like_a_variable_stays_the_table_in_the_file() {
    let table_xml = |name: &str| {
        format!(
            "<table xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" id=\"1\" \
             name=\"{name}\" displayName=\"{name}\" ref=\"A1:A3\"><tableColumns count=\"1\">\
             <tableColumn id=\"1\" name=\"Count\"/></tableColumns></table>"
        )
    };
    let rows = "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Count</v></c><c r=\"E1\"><v>1</v></c></row>\
                <row r=\"2\"><c r=\"A2\"><v>20</v></c></row>\
                <row r=\"3\"><c r=\"A3\"><v>25</v></c></row>";

    for (text, after_rename) in [
        (
            "=LET(rate,3,rate+SUM(Total))",
            "=LET(rate,3,rate+SUM(Rate[]))",
        ),
        (
            "=LET(rate,3,rate+SUM(Total[Count]))",
            "=LET(rate,3,rate+SUM(Rate[Count]))",
        ),
        (
            "=LAMBDA(rate,3+SUM(Total))(1)",
            "=LAMBDA(rate,3+SUM(Rate[]))(1)",
        ),
        (
            "=LET(other,3,other+SUM(Total))",
            "=LET(other,3,other+SUM(Rate))",
        ),
    ] {
        let before = table_xml("Total");
        let extras = Extras {
            table: Some(&before),
            ..Extras::default()
        };
        let (mut store, attached) = load(write_workbook_with(&[rows], &extras));
        let sheet = attached.sheets[0];
        store.set_formula(sheet, 0, 2, text, 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 2), "48", "{text}");

        let tables = store.sheet_objects(sheet, "table").unwrap();
        let renamed = tables[1..tables.len() - 1].replace("\"Total\"", "\"Rate\"");
        store.change_objects(&format!(
            "[{{\"type\":\"table\",\"sheetId\":\"sheet-1\",\"put\":{renamed}}}]"
        ));
        assert_eq!(formula(&store, sheet, 0, 2).as_deref(), Some(after_rename));

        let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);
        let (_, from_formula) = xml.split_once("<f").unwrap();
        let (saved, _) = from_formula.split_once("</f>").unwrap();
        let saved_rows = rows.replace(
            "<c r=\"E1\">",
            &format!("<c r=\"C1\"><f{saved}</f></c><c r=\"E1\">"),
        );
        let after = table_xml("Rate");
        let extras = Extras {
            table: Some(&after),
            ..Extras::default()
        };
        let (mut opened, attached) = load(write_workbook_with(&[&saved_rows], &extras));
        opened.recompute_all_sheets();
        assert_eq!(shown(&opened, attached.sheets[0], 0, 2), "48", "{saved}");
    }
}

/// Excel opens and writes `[0]!Rate` in each of these, and keeps the value (build 20625).
#[test]
fn a_name_of_the_workbook_reads_the_same_from_the_file() {
    let of_workbook = "<definedName name=\"Rate\">100</definedName>";
    let with_own =
        format!("<definedName name=\"Rate\" localSheetId=\"0\">7</definedName>{of_workbook}");

    for (names, text, in_file, value) in [
        (of_workbook, "=[0]!Rate+1", "<f>[0]!Rate+1</f>", "101"),
        (&*with_own, "=[0]!Rate+1", "<f>[0]!Rate+1</f>", "101"),
        (&*with_own, "=Rate+1", "<f>Rate+1</f>", "8"),
        (
            of_workbook,
            "=LET(rate,3,rate+[0]!Rate)",
            "(_xlpm.rate,3,_xlpm.rate+[0]!Rate)</f>",
            "103",
        ),
        (
            of_workbook,
            "=LET(other,3,other+[0]!Rate)",
            "(_xlpm.other,3,_xlpm.other+[0]!Rate)</f>",
            "103",
        ),
        (
            "<definedName name=\"Ifs\">_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)</definedName>",
            "=[0]!Ifs(3)+1",
            "[0]!Ifs(3)+1</f>",
            "7",
        ),
    ] {
        let extras = Extras {
            names,
            ..Extras::default()
        };
        let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>";
        let (mut store, attached) = load(write_workbook_with(&[rows], &extras));
        let sheet = attached.sheets[0];
        store.set_formula(sheet, 0, 0, text, 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 0), value, "{text}");

        let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);
        assert!(xml.contains(in_file), "{in_file} in {xml}");
        let (mut opened, again) = saved_and_opened(&mut store, sheet, names);
        opened.recompute_all_sheets();
        assert_eq!(formula(&opened, again, 0, 0).as_deref(), Some(text));
        assert_eq!(shown(&opened, again, 0, 0), value, "{text}, opened");
    }
}

/// In the file, only the variable has a prefix, and a sheet's own name comes first.
#[test]
fn a_name_beside_a_variable_in_a_file_is_the_one_of_its_sheet() {
    let names = "<definedName name=\"Rate\" localSheetId=\"0\">7</definedName>\
                 <definedName name=\"Rate\">100</definedName>";
    let in_file = "_xlfn.LET(_xlpm.rate,3,_xlpm.rate+Rate)";
    let rows = format!(
        "<row r=\"1\"><c r=\"A1\"><f>{in_file}</f></c>\
         <c r=\"B1\"><f t=\"shared\" si=\"0\" ref=\"B1:B2\">{in_file}</f></c>\
         <c r=\"E1\" t=\"str\"><v>Sum</v></c></row>\
         <row r=\"2\"><c r=\"B2\"><f t=\"shared\" si=\"0\"/></c><c r=\"E2\"><v>1</v></c></row>"
    );
    let table = format!(
        "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"E1:E2\">\
         <tableColumns count=\"1\"><tableColumn id=\"1\" name=\"Sum\">\
         <calculatedColumnFormula>{in_file}</calculatedColumnFormula>\
         </tableColumn></tableColumns></table>"
    );
    let extras = Extras {
        names,
        table: Some(&table),
        ..Extras::default()
    };

    let (mut store, attached) = load(write_workbook_with(&[&rows], &extras));

    let sheet = attached.sheets[0];
    store.recompute_all_sheets();
    for (row, column) in [(0, 0), (0, 1), (1, 1)] {
        let text = formula(&store, sheet, row, column);
        assert_eq!(text.as_deref(), Some("=LET(rate,3,rate+Sheet1!Rate)"));
        assert_eq!(shown(&store, sheet, row, column), "10");
    }
    let tables = store.sheet_objects(sheet, "table").unwrap();
    assert!(tables.contains("=LET(rate,3,rate+Sheet1!Rate)"), "{tables}");
}

/// As Excel writes them (build 20625), which shows `#VALUE!` for a name with the mark of a
/// function. `PIVOTBY` and the name of the other sheet aren't recorded.
#[test]
fn a_name_that_is_spelled_like_a_function_gets_no_mark() {
    let names = "<definedName name=\"Rate\">100</definedName>\
                 <definedName name=\"Sum\">_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)</definedName>\
                 <definedName name=\"Year\" localSheetId=\"0\">7</definedName>\
                 <definedName name=\"Abs\" localSheetId=\"1\">5</definedName>";
    for (text, in_file) in [
        ("=MAX(Rate,1)", "<f>MAX(Rate,1)</f>"),
        ("=MAX(1,year)", "<f>MAX(1,year)</f>"),
        ("=SUM(MAP(A1,ABS))", "_xlfn.MAP(A1,_xleta.ABS))</f>"),
        (
            "=MAX(GROUPBY(MAX(A1,1),A1,SUM,0,0))",
            "_xlfn.GROUPBY(MAX(A1,1),A1,_xleta.SUM,0,0))</f>",
        ),
        (
            "=MAX(PIVOTBY(A1,A1,A1,SUM,0,0))",
            "_xlfn.PIVOTBY(A1,A1,A1,_xleta.SUM,0,0))</f>",
        ),
    ] {
        let extras = Extras {
            names,
            ..Extras::default()
        };
        let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><v>2</v></c></row>";
        let (mut store, attached) = load(write_workbook_with(&[rows, rows], &extras));
        let sheet = attached.sheets[0];
        store.set_formula(sheet, 0, 1, text, 0);
        store.recompute(sheet);

        let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);

        assert!(xml.contains(in_file), "{in_file} in {xml}");
    }
}

/// As Excel writes it (build 20625) after the name of a `LAMBDA` became `Sum`.
#[test]
fn a_call_of_a_name_that_is_spelled_like_a_function_calls_the_name() {
    let twice = "_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)";
    let of_workbook = format!("<definedName name=\"Sum\">{twice}</definedName>");
    let of_sheet = format!("<definedName name=\"Sum\" localSheetId=\"0\">{twice}</definedName>");
    for (names, in_file, text, value) in [
        (&of_workbook, "1+_xludf.Sum(3)", "=1+[0]!Sum(3)", "7"),
        (
            &of_workbook,
            "SUM(_xludf.Sum(A2),1)",
            "=SUM([0]!Sum(A2),1)",
            "9",
        ),
        (&of_sheet, "1+_xludf.Sum(3)", "=1+Sheet1!Sum(3)", "7"),
        // A function of the user's own keeps its text.
        (
            &of_workbook,
            "SUM(_xludf.Mine(3))",
            "=SUM(_xludf.Mine(3))",
            "#NAME?",
        ),
        (&of_workbook, "1+SUM(3)", "=1+SUM(3)", "4"),
    ] {
        let extras = Extras {
            names,
            ..Extras::default()
        };
        let rows = format!(
            "<row r=\"1\"><c r=\"A1\"><f>{in_file}</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>4</v></c></row>"
        );
        let (mut store, attached) = load(write_workbook_with(&[&rows], &extras));
        let sheet = attached.sheets[0];
        store.recompute_all_sheets();

        assert_eq!(formula(&store, sheet, 0, 0).as_deref(), Some(text));
        assert_eq!(shown(&store, sheet, 0, 0), value, "{text}");
        let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);
        assert!(
            xml.contains(&format!("{}</f>", &text[1..])),
            "{text} in {xml}"
        );
    }
}

/// Every cell's formula and shown value, row by row.
fn content(store: &CellStore, sheet: u32) -> Vec<String> {
    let columns = store.sheets[SheetHandle::from_raw(sheet)].cells.n_cols();
    let places = (0..12).flat_map(|row| (0..columns).map(move |column| (row, column)));
    places
        .map(|(row, column)| {
            let source = formula(store, sheet, row, column).unwrap_or_default();
            format!("{source} {}", shown(store, sheet, row, column))
        })
        .collect()
}

const ROWS: &str = "<row r=\"1\"><c r=\"A1\"><v>1.5</v></c><c r=\"B1\" t=\"str\"><v> a&lt;b </v></c>\
     <c r=\"C1\" t=\"b\"><v>1</v></c><c r=\"D1\" t=\"e\"><v>#DIV/0!</v></c></row>\
     <row r=\"3\"><c r=\"A3\"><f>A1*2</f></c><c r=\"B3\"><f>B1&amp;\"x\"</f></c>\
     <c r=\"C3\"><f>_xlfn.LET(_xlpm.x,A1,_xlpm.x+1)</f></c><c r=\"D3\"><f>1/0</f></c></row>\
     <row r=\"5\"><c r=\"A5\" cm=\"1\"><f t=\"array\" ref=\"A5:B7\">_xlfn.SEQUENCE(3,2)</f></c></row>\
     <row r=\"9\"><c r=\"C9\"><v>7</v></c></row>\
     <row r=\"12\"><c r=\"D12\"><v>8</v></c></row>";

fn loaded() -> (CellStore, u32) {
    let (mut store, attached) = load(write_workbook(&[ROWS]));
    let sheet = attached.sheets[0];
    store.set_formula(sheet, 4, 0, "=SEQUENCE(3,2)", 0);
    store.recompute(sheet);
    (store, sheet)
}

type Change = fn(&mut CellStore, u32);

/// Whatever happens to the workbook after a few rows, the file has what was there before.
#[test]
fn a_file_has_the_state_at_its_start() {
    let changes: [(&str, Change); 6] = [
        ("a value", |store, sheet| {
            store.set_number(sheet, 8, 2, 70.0, 0);
            store.recompute(sheet);
        }),
        ("an input of formulas and a spill", |store, sheet| {
            store.set_number(sheet, 0, 0, 99.0, 0);
            store.set_formula(sheet, 4, 0, "=SEQUENCE(2,2,50)", 0);
            store.recompute(sheet);
        }),
        ("columns", |store, sheet| {
            assert!(store.insert_cols(sheet, 1, 3).is_some());
            store.recompute(sheet);
        }),
        ("the sheet's name", |store, sheet| {
            assert!(store.rename_sheet(sheet, "s", "Other"));
        }),
        ("the sheet itself", |store, sheet| {
            assert!(store.remove_sheet(sheet));
        }),
        ("its texts, which get new numbers", |store, sheet| {
            store.set_string(sheet, 0, 1, "something else", 0);
            store.set_string(sheet, 11, 2, "new", 0);
            store.recompute(sheet);
            store.compact_string_storage();
            store.set_string(sheet, 11, 1, "newer", 0);
        }),
    ];

    for (name, change) in changes {
        for rows_before in 0..5 {
            let (mut store, sheet) = loaded();
            assert!(store.set_sheet_name(sheet, "s", "Sheet1"));
            store.set_formula(sheet, 11, 1, "=Sheet1!A1+1", 0);
            store.recompute(sheet);
            let expected = export(&mut store, sheet, SheetOptions::default(), 1000).file;

            let mut writer = started_sheet();
            let mut cells = WorkbookCells::start(&mut store);
            let mut export = SheetExport::new(sheet, plain_options(&cells, &store, sheet));
            for _ in 0..rows_before {
                let slice = export
                    .rows(&store, &mut writer, &mut Host)
                    .write(&mut cells, 1);
                assert_eq!(slice, Ok(true));
            }
            cells.before_change(&store);
            change(&mut store, sheet);
            while export
                .rows(&store, &mut writer, &mut Host)
                .write(&mut cells, 1)
                .unwrap()
            {
                cells.before_change(&store);
                store.set_number(sheet, 11, 3, 0.5, 0);
            }

            let file = writer.finish().unwrap().finish().unwrap();
            assert!(file == expected, "{name} changed after {rows_before} rows");
        }
    }
}

/// A cancelled export keeps nothing: the pool of texts is cleaned again as soon as it is gone.
#[test]
fn an_export_that_ends_halfway_lets_the_store_clean_its_texts() {
    let (mut store, sheet) = loaded();
    let epoch = store.string_pool_epoch();
    {
        let mut writer = started_sheet();
        let mut cells = WorkbookCells::start(&mut store);
        let mut export = SheetExport::new(sheet, plain_options(&cells, &store, sheet));
        let slice = export
            .rows(&store, &mut writer, &mut Host)
            .write(&mut cells, 1);
        assert_eq!(slice, Ok(true));
        cells.before_change(&store);
        store.set_string(sheet, 0, 1, "in place of another text", 0);
        store.compact_string_storage();
        assert_eq!(store.string_pool_epoch(), epoch, "the export has texts");
    }

    store.compact_string_storage();
    assert_ne!(store.string_pool_epoch(), epoch);
}

/// A slice may end anywhere, and the file is the same.
#[test]
fn a_sheet_comes_back_whatever_the_slices() {
    let (mut store, sheet) = loaded();
    let whole = export(&mut store, sheet, SheetOptions::default(), 1000);
    assert_eq!(whole.problems.as_slice(), []);

    for slice in [1, 2, 3] {
        let sliced = export(&mut store, sheet, SheetOptions::default(), slice);
        assert_eq!(sliced.file, whole.file, "{slice} rows a time");
    }

    let (read, attached) = load(whole.file);
    assert_eq!(problems(&attached), []);
    let (before, after) = (content(&store, sheet), content(&read, attached.sheets[0]));
    assert_eq!(after, before);
}

#[test]
fn a_spill_fills_its_area_and_a_blocked_one_says_why() {
    let (mut store, sheet) = loaded();
    let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);
    assert!(
        xml.contains("ref=\"A5:B7\">_xlfn.SEQUENCE(3,2)</f><v>1</v></c><c r=\"B5\"><v>2</v>"),
        "{xml}"
    );

    store.set_number(sheet, 5, 1, 9.0, 0);
    store.recompute(sheet);
    let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);
    assert!(
        xml.contains(
            "<c r=\"A5\" vm=\"1\" cm=\"1\" t=\"e\"><f t=\"array\" aca=\"1\" ca=\"1\" ref=\"A5\">"
        ),
        "{xml}"
    );
}

const NAMES_OF_EVERY_KIND: &str = "<definedName name=\"Prices\">Sheet1!$A$1:$A$3</definedName>\
     <definedName name=\"Same\">Prices</definedName>\
     <definedName name=\"Moved\">OFFSET(Sheet1!$A$1,0,0,3,1)</definedName>\
     <definedName name=\"Top\">{1,2}</definedName>\
     <definedName name=\"Sheet1\">Sheet1!$A$1:$A$3</definedName>\
     <definedName name=\"Double\">_xlfn.LAMBDA(_xlpm.v,_xlpm.v*2)</definedName>\
     <definedName name=\"Rate\">Sheet1!$A$1</definedName>\
     <definedName name=\"Own\">Sheet1!$A$1</definedName>\
     <definedName name=\"Own\" localSheetId=\"0\">Sheet1!$A$1:$A$3</definedName>";

/// Without the mark, Excel takes one value of each name for several cells, and the result changes.
#[test]
fn a_formula_over_a_name_is_marked_like_one_over_its_cells() {
    let marked = [
        "=SUM(prices*2)",
        "=SUM(Same*2)",
        "=SUM(Moved*2)",
        "=SUM(Own*2)",
        "=SUM(Sheet1!Own*2)",
        "=IFERROR(LET(x,Prices,SUM(x*2)),0)",
        "=IFERROR(LET(x,A1:A3,SUM(x*2)),0)",
        "=LAMBDA(x,SUM(x*2))(Prices)",
        "=LAMBDA(x,SUM(x*2))(A1:A3)",
        "=LAMBDA(x,SUM(Prices*x))(2)",
        "=LAMBDA(x,LET(y,x,SUM(y*2)))(Prices)",
        "=SUM(BYROW(Prices,LAMBDA(x,SUM(x*2))))",
        "=SUM(Prices*2)+@Prices",
        "=SUM(LARGE(Prices,Top))",
        "=SUM(Double(Prices)*2)",
        "=SUM(Unheard(Prices)*2)",
        "=LAMBDA(Prices,SUM(Prices*2))(2)",
        "=LAMBDA(x,SUBTOTAL(109,x))(Prices)",
        "=REDUCE(0,Prices,LAMBDA(a,b,a+b))",
        "=SUMPRODUCT(IF(Prices>2,1,0))",
        "=SUM(Undefined*2)",
        "=LAMBDA(x,x+1)",
        "=LAMBDA(x,x)(A1)",
        "=REDUCE(0,A1:A3,LAMBDA(a,b,VSTACK(a,b)))",
    ];
    let plain = [
        "=SUM(Prices)",
        "=SUM(Rate*2)",
        "=SUM(@Prices*2)",
        "=SUMPRODUCT(Prices*2)",
        "=SUMPRODUCT(LARGE(Prices,Top))",
        "=SUM(LARGE(Prices,{1,2}))",
        "=SUM(Sheet1!A1*2)",
        "=LET(Prices,A1,Prices*2)",
        "=SUM(Double(Prices))",
        "=INDEX(Prices,2)",
        "=INDEX(Prices,MATCH(2,Prices,0))",
        "=LAMBDA(x,x)",
    ];
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"AZ1\"><v>0</v></c></row>\
           <row r=\"2\"><c r=\"A2\"><v>2</v></c></row>\
           <row r=\"3\"><c r=\"A3\"><v>3</v></c></row>",
        ],
        &Extras {
            names: NAMES_OF_EVERY_KIND,
            ..Extras::default()
        },
    );

    let (mut store, attached) = load(file);
    let sheet = attached.sheets[0];
    let formulas = marked.iter().chain(&plain);
    for (column, source) in (1..).zip(formulas) {
        store.set_formula(sheet, 0, column, source, 0);
    }
    store.recompute(sheet);
    let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);

    let cells: Vec<_> = xml
        .split("<c ")
        .filter(|cell| cell.contains("<f"))
        .collect();
    assert_eq!(cells.len(), marked.len() + plain.len());
    let (with_mark, without) = cells.split_at(marked.len());
    for (cell, source) in with_mark.iter().zip(marked) {
        assert!(cell.contains("cm=\"1\""), "{source}: {cell}");
    }
    for (cell, source) in without.iter().zip(plain) {
        assert!(!cell.contains("cm=\"1\""), "{source}: {cell}");
    }
}

/// Excel puts an `@` back where it cuts a name for several cells, so a file from Excel keeps its
/// text.
#[test]
fn an_intersected_name_is_written_as_in_a_file_from_excel() {
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><f>Prices*2</f></c>\
           <c r=\"C1\"><v>0</v></c></row><row r=\"3\"><c r=\"A3\"><v>3</v></c></row>",
        ],
        &Extras {
            names: "<definedName name=\"Prices\">Sheet1!$A$1:$A$3</definedName>",
            ..Extras::default()
        },
    );

    let (mut store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(formula(&store, sheet, 0, 1).as_deref(), Some("=@Prices*2"));
    store.set_formula(sheet, 0, 2, "=LET(x,1,x+@Prices)", 0);
    store.recompute(sheet);

    let xml = sheet_xml(&export(&mut store, sheet, SheetOptions::default(), 5).file);
    assert!(xml.contains("<f>Prices*2</f>"), "{xml}");
    assert!(xml.contains("_xlpm.x+Prices)</f>"), "{xml}");
}

/// Recorded in Excel 16.0.20625: every name for several values gets an `@`, also one for an array
/// written out. The same array written in the formula keeps its values.
#[test]
fn an_old_formula_over_a_name_for_an_array_reads_as_in_excel_and_is_saved_unchanged() {
    let names = "<definedName name=\"Prices\">Sheet1!$A$1:$A$5</definedName>\
         <definedName name=\"Top\">{1,2}</definedName>\
         <definedName name=\"Doubled\">Sheet1!$A$1:$A$5/10</definedName>";
    let recorded = [
        ("Top", "=@Top", "1"),
        ("Top*2", "=@Top*2", "2"),
        ("SUM(Top*2)", "=SUM(@Top*2)", "2"),
        ("SUM(LARGE(Prices,Top))", "=SUM(LARGE(Prices,@Top))", "50"),
        (
            "SUM(LARGE(Prices,{1,2}))",
            "=SUM(LARGE(Prices,{1,2}))",
            "90",
        ),
        ("SUM(INDEX(Prices,Top))", "=SUM(INDEX(Prices,@Top))", "10"),
        ("Doubled", "=@Doubled", "1"),
        ("SUM(Doubled*2)", "=SUM(@Doubled*2)", "2"),
        (
            "SUM(LARGE(Prices,Doubled))",
            "=SUM(LARGE(Prices,@Doubled))",
            "50",
        ),
        ("IF(Top>1,1,0)", "=IF(@Top>1,1,0)", "0"),
        ("SUM(IF(Top>1,1,0))", "=SUM(IF(@Top>1,1,0))", "0"),
        (
            "SUMPRODUCT(LARGE(Prices,Top))",
            "=SUMPRODUCT(LARGE(Prices,Top))",
            "90",
        ),
    ];
    let rows: String = (1..)
        .zip(recorded)
        .map(|(row, (written, _, _))| {
            let price = if row <= 5 { format!("<v>{}</v>", row * 10) } else { String::new() };
            let text = written.replace('>', "&gt;");
            format!("<row r=\"{row}\"><c r=\"A{row}\">{price}</c><c r=\"C{row}\"><f>{text}</f></c></row>")
        })
        .collect();
    let extras = Extras {
        names,
        ..Extras::default()
    };
    let (mut store, attached) = load(write_workbook_with(&[&rows], &extras));
    let sheet = attached.sheets[0];
    let (opened, opened_sheet) = saved_and_opened(&mut store, sheet, names);

    for (row, (written, text, value)) in (0..).zip(recorded) {
        for (read, of) in [(&store, sheet), (&opened, opened_sheet)] {
            assert_eq!(
                formula(read, of, row, 2).as_deref(),
                Some(text),
                "{written}"
            );
            assert_eq!(shown(read, of, row, 2), value, "{written}");
        }
    }
}

/// `@` is left out of the file only where the import puts it back, which it doesn't in a formula
/// with the array mark.
#[test]
fn typed_formulas_over_names_show_the_same_after_saving_and_opening() {
    let names = "<definedName name=\"Prices\">Sheet1!$A$1:$A$3</definedName>\
         <definedName name=\"Top\">{1,2}</definedName>\
         <definedName name=\"Double\">_xlfn.LAMBDA(_xlpm.v,_xlpm.v*2)</definedName>";
    let formulas = [
        "=Double(Prices)+@Prices",
        "=LAMBDA(x,x)(A1:A3)+@A1:A3",
        "=SUM(Double(Prices))+@Prices",
        "=SUM(Top*2)+@Top",
        "=SUM(LARGE(Prices,Top))",
        "=SUM(IF(Top>1,1,0))",
    ];
    let extras = Extras {
        names,
        ..Extras::default()
    };
    let numbers = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"Z1\"><v>0</v></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>2</v></c></row><row r=\"3\"><c r=\"A3\"><v>3</v></c></row>\
         <row r=\"12\"><c r=\"A12\"><v>0</v></c></row>";
    let (mut store, attached) = load(write_workbook_with(&[numbers], &extras));
    let sheet = attached.sheets[0];
    for (column, source) in (1..).zip(formulas) {
        store.set_formula(sheet, 0, column, source, 0);
        store.set_formula(sheet, 5, column, source, 0);
        // No result of several cells has room in the second place.
        store.set_number(sheet, 6, column, 9.0, 0);
    }
    store.recompute(sheet);
    assert_eq!(shown(&store, sheet, 2, 1), "7");
    assert_eq!(shown(&store, sheet, 5, 1), "#SPILL!");

    let (opened, opened_sheet) = saved_and_opened(&mut store, sheet, names);
    assert_eq!(content(&opened, opened_sheet), content(&store, sheet));
}

/// The first formula has more brackets than the engine reads, so it shows an error. In the second,
/// each `LAMBDA` gets its value from the next one, a chain far longer than the brackets are deep.
#[test]
fn long_chains_of_lambdas_are_saved_with_the_stack_of_a_browser() {
    const BROWSER_STACK_BYTES: usize = 1 << 20;

    let saving = std::thread::Builder::new()
        .stack_size(BROWSER_STACK_BYTES)
        .spawn(save_long_chains_of_lambdas);
    saving.unwrap().join().unwrap();
}

fn save_long_chains_of_lambdas() {
    let names = "<definedName name=\"Prices\">Sheet1!$A$1:$A$3</definedName>";
    let nested = (0..300).fold("Prices*2".to_owned(), |inner, _| {
        format!("LAMBDA(q,SUM(q*2))({inner})")
    });
    let chained = (0..24).fold("SUM(Prices*2)".to_owned(), |inner, _| {
        let steps = (0..24).fold("s".to_owned(), |body, _| format!("LAMBDA(s,{body})(s)"));
        format!("LAMBDA(s,{steps})({inner})")
    });
    let extras = Extras {
        names,
        ..Extras::default()
    };
    let numbers = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"C1\"><v>0</v></c></row>\
         <row r=\"12\"><c r=\"A12\"><v>0</v></c></row>";
    let (mut store, attached) = load(write_workbook_with(&[numbers], &extras));
    let sheet = attached.sheets[0];
    store.set_formula(sheet, 0, 1, &format!("={nested}"), 0);
    store.set_formula(sheet, 0, 2, &format!("={chained}"), 0);
    store.recompute(sheet);

    let (opened, opened_sheet) = saved_and_opened(&mut store, sheet, names);
    assert_eq!(shown(&opened, opened_sheet, 0, 1), "#VALUE!");
    assert_eq!(shown(&opened, opened_sheet, 0, 2), "2");
}

#[test]
fn formats_go_by_column_and_a_blank_cell_keeps_its_own() {
    let (mut store, sheet) = loaded();
    store.set_number(sheet, 0, 0, 1.0, 5);
    store.set_number(sheet, 0, 2, 1.0, 5);
    store.clear_cell(sheet, 1, 2, 5);
    let styles = WorkbookCells::start(&mut store).column_styles(&store, sheet);
    assert!(styles.contains(&(0, 5)) && styles.contains(&(2, 5)) && !styles.contains(&(1, 5)));

    let options = SheetOptions {
        formats: [((0, 5), 1), ((2, 5), 2)].into_iter().collect(),
        ..SheetOptions::default()
    };
    let xml = sheet_xml(&export(&mut store, sheet, options, 5).file);
    assert!(xml.contains("<c r=\"A1\" s=\"1\"><v>1</v></c>"), "{xml}");
    assert!(
        xml.contains("<row r=\"2\"><c r=\"C2\" s=\"2\"/></row>"),
        "{xml}"
    );
}

/// A file numbers its formats in this order, so equal workbooks give equal files.
#[test]
fn styles_are_listed_by_column_and_number() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 40);
    for (row, style) in (0..40).rev().enumerate() {
        store.set_number(sheet, row, 0, 1.0, style);
        store.set_number(sheet, row, 1, 1.0, style);
    }

    let styles = WorkbookCells::start(&mut store).column_styles(&store, sheet);

    let expected = [0, 1].map(|column| (0..40).map(move |style| (column, style)));
    assert!(styles.into_iter().eq(expected.into_iter().flatten()));
}

#[test]
fn formulas_that_excel_refuses_or_that_start_something_are_not_written() {
    let (mut store, sheet) = loaded();
    store.set_formula(sheet, 9, 0, "=RTD(\"a\",,\"b\")", 0);
    store.set_formula(sheet, 9, 1, "=1+", 0);
    store.set_formula(sheet, 9, 2, "=[Budget.xlsx]Plan!A1", 0);
    store.set_formula(sheet, 9, 3, "=NOW()", 0);
    store.recompute(sheet);

    let exported = export(&mut store, sheet, SheetOptions::default(), 5);

    let xml = sheet_xml(&exported.file);
    let row = &xml[xml.find("<row r=\"10\">").unwrap()..];
    assert!(!row.contains("RTD(") && !row.contains("1+"), "{row}");
    assert!(row.contains("<f>[1]Plan!A1</f>"), "{row}");
    assert!(row.contains("<f ca=\"1\">NOW()</f>"), "{row}");
    let problems = exported.problems.as_slice().iter();
    let found: Vec<_> = problems
        .map(|problem| {
            let place = problem.location.as_ref().map(ToString::to_string);
            (problem.code, place)
        })
        .collect();
    let expected = [
        (ProblemCode::LiveDataFormula, Some("A10".to_owned())),
        (ProblemCode::RefusedFormula, Some("B10".to_owned())),
    ];
    assert_eq!(found, expected);
}

/// A pivot table's output reaches past the store's cells, and a link has a format of its own.
#[test]
fn replaced_cells_take_the_place_of_the_stores() {
    let (mut store, sheet) = loaded();
    let cell = |at, format, value| ReplacedCell { at, format, value };
    let text = |text: &str| Some(ReplacedValue::Text(text.to_owned()));
    let options = || SheetOptions {
        replaced: vec![
            cell((0, 0), 1, None),
            cell((0, 2), 2, text("over")),
            cell((0, 5), 0, text("beside")),
            cell((1, 1), 0, Some(ReplacedValue::Number(5.0))),
            cell((2, 0), 1, None),
            cell((20, 0), 2, Some(ReplacedValue::Blank)),
        ],
        ..SheetOptions::default()
    };

    let whole = export(&mut store, sheet, options(), 1000).file;
    for slice in [1, 2, 3] {
        assert_eq!(export(&mut store, sheet, options(), slice).file, whole);
    }

    let xml = sheet_xml(&whole);
    for expected in [
        "<c r=\"A1\" s=\"1\"><v>1.5</v></c><c r=\"B1\" t=\"s\">",
        "</c><c r=\"C1\" s=\"2\" t=\"s\"><v>1</v></c><c r=\"D1\" t=\"e\">",
        "</c><c r=\"F1\" t=\"s\"><v>2</v></c></row><row r=\"2\"><c r=\"B2\"><v>5</v></c></row>",
        "<c r=\"A3\" s=\"1\"><f>A1*2</f>",
        "<row r=\"21\"><c r=\"A21\" s=\"2\"/></row></sheetData>",
    ] {
        assert!(xml.contains(expected), "{expected} in {xml}");
    }
}

/// The engine says in the first cell of a pivot table that it can't show it. Excel has no such
/// error.
#[test]
fn a_pivot_table_without_output_leaves_its_cell_blank() {
    let first_row = |store: &mut CellStore, sheet| {
        let xml = sheet_xml(&export(store, sheet, SheetOptions::default(), 5).file);
        let end = xml.find("</row>").unwrap_or(xml.len());
        xml[xml.find("<sheetData").unwrap()..end].to_owned()
    };

    let (mut store, source, output) = pivot_tests::fixture(6);
    pivot_tests::install(&mut store, source, output, 6, &[0]);
    assert!(first_row(&mut store, output).contains("<c r=\"A1\""));

    store.set_number(output, 1, 1, 5.0, 0);
    store.recompute(output);
    assert_eq!(shown(&store, output, 0, 0), "#SPILL!");
    let blocked = first_row(&mut store, output);
    assert!(!blocked.contains("A1"), "{blocked}");

    store.clear_cell(output, 1, 1, 0);
    assert!(store.remove_sheet(source));
    store.recompute(output);
    assert_eq!(shown(&store, output, 0, 0), "#REF!");
    let lost = first_row(&mut store, output);
    assert!(!lost.contains("A1"), "{lost}");
}
