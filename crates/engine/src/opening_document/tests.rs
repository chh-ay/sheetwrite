use sheetwrite_base::CellPos;
use sheetwrite_document::{
    edits_from_json, from_json, ArrivingCells, BlockParts, BlockSize, CellBlockBuilder, CellOffset,
    CellSource, DocumentHead, EditOptions, NewFormula, OnDemandCode, Opening, Problem, ProblemCode,
    SheetKind, SheetVisibility,
};

use super::{OpenedDocument, OpeningDocument};
use crate::store::CellStore;

const CELLS_MAX: u32 = 10_000;

/// What a cell holds: a number, or a formula with its saved result.
enum Given {
    Number(f64),
    Formula(&'static str, Option<f64>),
}

use Given::{Formula, Number};

/// One column, with a style number for each cell.
fn column(cells: &[(Given, u32)]) -> Vec<u8> {
    let size = BlockSize::new(u32::try_from(cells.len()).unwrap(), 1).unwrap();
    let mut block = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    for (row, (given, style)) in (0..).zip(cells) {
        let at = CellOffset { row, column: 0 };
        let content = match *given {
            Number(number) => CellSource::Number(number),
            Formula(text, saved) => {
                let new = NewFormula {
                    text: block.add_text(text).unwrap(),
                    held_spill: None,
                    saved: saved.map(CellSource::Number),
                };
                CellSource::Formula(block.add_formula(new).unwrap())
            }
        };
        block.set_content(at, content).unwrap();
        block.set_style(at, *style).unwrap();
    }
    block.finish().to_bytes()
}

/// `sheets` and `more` are the lists and other fields of the head. Each block is for the sheet with
/// this id.
fn opening(
    sheets: &str,
    more: &str,
    blocks: &[(&str, &str, Vec<u8>)],
) -> Result<OpeningDocument, Box<Problem>> {
    let text = format!(r#"{{"version":1,"sheets":[{sheets}]{more}}}"#);
    let head = DocumentHead::from_json(&text, OnDemandCode::Loaded)?;
    let mut cells = ArrivingCells::of(&head, CELLS_MAX);
    for (sheet, first, bytes) in blocks {
        let sheet_id = from_json(&format!("\"{sheet}\"")).unwrap();
        let first_cell: CellPos = from_json(&format!("\"{first}\"")).unwrap();
        cells.add(&sheet_id, first_cell, bytes)?;
    }
    OpeningDocument::new(CellStore::new(), head, cells.finish()?)
}

fn opened(sheets: &str, more: &str, blocks: &[(&str, &str, Vec<u8>)]) -> OpenedDocument {
    let opening = opening(sheets, more, blocks).unwrap();
    opening.finish(Opening::new(1)).unwrap()
}

fn number(document: &OpenedDocument, sheet: u32, row: usize, column: usize) -> f64 {
    document.workbook.store().get_cell(sheet, row, column).num()
}

#[test]
fn a_document_opens_with_its_saved_results_and_reads_no_formula() {
    let sheets = r#"{"sheetId":"s1","name":"Orders","cells":["A1","A3"]},{"sheetId":"s2","name":"Rates","cells":["B2"]}"#;
    let blocks = [
        ("s2", "B2", column(&[(Number(7.0), 0)])),
        (
            "s1",
            "A3",
            column(&[(Formula("=A1+Rates!B2", Some(99.0)), 0)]),
        ),
        ("s1", "A1", column(&[(Number(1.0), 0), (Number(2.0), 0)])),
    ];

    let mut opening = opening(sheets, "", &blocks).unwrap();
    while opening.store_next().unwrap() {}
    assert!(opening.store.has_unread_formulas());
    assert_eq!(opening.store.get_cell(0, 2, 0).num(), 99.0);

    let mut document = opening.finish(Opening::new(1)).unwrap();
    assert!(document.problems.is_empty() && document.saved_results_hold);
    let sheets = document.sheets.iter();
    let sizes: Vec<_> = sheets
        .map(|own| (own.sheet, own.used_rows, own.used_columns))
        .collect();
    assert_eq!(sizes, [(0, 3, 1), (1, 2, 2)]);

    assert_eq!(document.workbook.formula_problems(), []);
    assert_eq!(number(&document, 0, 2, 0), 8.0);
}

/// A page can show something between two calls, so each of them does a part.
#[test]
fn each_call_stores_one_block_or_ends_a_sheet() {
    let sheets =
        r#"{"sheetId":"s1","name":"Orders","cells":["A1","A2"]},{"sheetId":"s2","name":"Rates"}"#;
    let blocks = [
        ("s1", "A1", column(&[(Number(1.0), 0)])),
        ("s1", "A2", column(&[(Number(2.0), 0)])),
    ];
    let mut document = opening(sheets, "", &blocks).unwrap();

    let mut calls = 1;
    while document.store_next().unwrap() {
        calls += 1;
    }

    assert_eq!(calls, 4);
}

#[test]
fn formulas_read_the_names_of_the_document() {
    let sheets = r#"{"sheetId":"s1","name":"My data","cells":["A1"],"objects":[
        {"type":"name","object":{"id":"n1","name":"Rate","target":{"cells":{"sheetId":"s1","area":"A1"}}}}]}"#;
    let more = r#","objects":[
        {"type":"name","object":{"id":"n2","name":"Column","target":{"cells":{"sheetId":"s1","area":"B:B"}}}},
        {"type":"name","object":{"id":"n3","name":"Double","target":{"formula":"=ROWS(Column)*2"}}},
        {"type":"name","object":{"id":"n4","name":"Damaged","target":{"formula":"=SUM("}}}]"#;
    let block = column(&[
        (Number(5.0), 0),
        (Formula("=Rate+1", Some(0.0)), 0),
        (Formula("=SUM(Column)", Some(3.0)), 0),
        (Formula("=ROWS(Column)", Some(0.0)), 0),
        (Formula("=Double", Some(0.0)), 0),
    ]);

    let mut document = opened(sheets, more, &[("s1", "A1", block)]);

    assert!(document.saved_results_hold);
    let problems = document.workbook.formula_problems();
    let codes: Vec<_> = problems.iter().map(|problem| problem.code).collect();
    assert_eq!(codes, [ProblemCode::NameNotLoaded]);
    assert!(problems[0].message.contains("Damaged"), "{problems:?}");
    let shown = [1, 2, 3, 4].map(|row| number(&document, 0, row, 0));
    assert_eq!(shown, [6.0, 0.0, 1_048_576.0, 2_097_152.0]);
}

#[test]
fn formulas_read_the_tables_of_the_document() {
    let sheets = r#"{"sheetId":"s1","name":"Data","cells":["A2","C1"],"objects":[
        {"type":"table","object":{"id":"t1","name":"Sales","area":"A1:A3","columns":[{"id":"c0","name":"Units"}]}}]}"#;
    let blocks = [
        ("s1", "A2", column(&[(Number(2.0), 0), (Number(3.0), 0)])),
        (
            "s1",
            "C1",
            column(&[(Formula("=SUM(Sales[Units])", Some(0.0)), 0)]),
        ),
    ];

    let mut document = opened(sheets, "", &blocks);

    assert_eq!(document.workbook.formula_problems(), []);
    assert_eq!(number(&document, 0, 0, 2), 5.0);
}

/// Else every old question would stop for good in such a workbook.
#[test]
fn a_name_that_cannot_be_read_waits_only_once() {
    let more = r#","objects":[{"type":"name","object":{"id":"n1","name":"Damaged","target":{"formula":"=SUM("}}}]"#;
    let block = column(&[(Number(5.0), 0)]);
    let sheets = r#"{"sheetId":"s1","name":"Data","cells":["A1"]}"#;

    let mut document = opened(sheets, more, &[("s1", "A1", block)]);

    for _ in 0..2 {
        assert_eq!(document.workbook.formula_problems().len(), 1);
        assert_eq!(number(&document, 0, 0, 0), 5.0);
    }
}

#[test]
fn a_filter_is_named_because_its_hidden_rows_count_as_hidden_by_hand() {
    let sheet = |condition: &str| {
        format!(
            r#"{{"sheetId":"s1","name":"Data","settings":{{"filter":{{"area":"A1:B9","columns":[{{"column":"A"{condition}}}],"sortKeys":[]}}}}}}"#
        )
    };
    let top = r#","condition":{"top":{"count":1}}"#;

    let codes = [r#","hidesButton":true"#, top].map(|condition| {
        let document = opened(&sheet(condition), "", &[]);
        let problems = document.problems.iter();
        problems.map(|problem| problem.code).collect::<Vec<_>>()
    });

    assert_eq!(codes, [vec![], vec![ProblemCode::HiddenRowsNotRead]]);
}

#[test]
fn saved_results_do_not_hold_when_a_name_changes_by_itself() {
    let sheets = r#"{"sheetId":"s1","name":"Data","cells":["A1"]}"#;
    let name = |formula: &str| {
        format!(
            r#","objects":[{{"type":"name","object":{{"id":"n1","name":"Now","target":{{"formula":"{formula}"}}}}}}]"#
        )
    };
    let block = || column(&[(Formula("=Now", Some(3.0)), 0)]);

    for (formula, holds) in [("=TODAY()", false), ("=1+2", true)] {
        let document = opened(sheets, &name(formula), &[("s1", "A1", block())]);
        assert_eq!(document.saved_results_hold, holds, "{formula}");
    }
    let without_formula = column(&[(Number(1.0), 0)]);
    let unused = opened(sheets, &name("=TODAY()"), &[("s1", "A1", without_formula)]);
    assert!(unused.saved_results_hold);
}

/// One hidden row is far below the cells, and one has no height.
#[test]
fn subtotals_leave_out_the_hidden_rows_of_the_document() {
    let sheets = r#"{"sheetId":"s1","name":"Data","cells":["A1"],"settings":{"rows":[
        {"firstIndex":1,"lastIndex":1,"settings":{"isHidden":true}},
        {"firstIndex":2,"lastIndex":2,"settings":{"height":{"points":0,"source":"set"}}},
        {"firstIndex":4999,"lastIndex":4999,"settings":{"isHidden":true}}]}}"#;
    let block = column(&[
        (Number(1.0), 0),
        (Number(20.0), 0),
        (Number(300.0), 0),
        (Formula("=SUBTOTAL(109,A1:A3)", Some(0.0)), 0),
        (Formula("=SUBTOTAL(9,A1:A3)", Some(0.0)), 0),
    ]);

    let mut document = opened(sheets, "", &[("s1", "A1", block)]);

    assert_eq!(document.workbook.formula_problems(), []);
    assert_eq!(number(&document, 0, 3, 0), 1.0);
    assert_eq!(number(&document, 0, 4, 0), 321.0);
    assert_eq!(document.workbook.store().row_count(0), 5_000);
}

#[test]
fn circles_are_calculated_when_the_document_says_so() {
    let sheets = r#"{"sheetId":"s1","name":"Data","cells":["A1"]}"#;
    let iterates =
        r#","settings":{"calculation":{"iterates":true,"maxIterations":10,"maxChange":0.001}}"#;
    let block = || column(&[(Formula("=A1+1", Some(0.0)), 0)]);

    let results = ["", iterates].map(|more| {
        let mut document = opened(sheets, more, &[("s1", "A1", block())]);
        assert_eq!(document.workbook.formula_problems(), []);
        number(&document, 0, 0, 0)
    });

    assert_eq!(results, [0.0, 10.0]);
}

/// The document lists one style twice, so its own numbers aren't those of the store.
#[test]
fn cells_keep_their_formats_and_the_sheet_its_locks() {
    let sheets = r#"{"sheetId":"s1","name":"Data","cells":["A1"],"settings":{"protection":{}}},{"sheetId":"s2","name":"Lists","visibility":"hidden"}"#;
    let more = r#","styles":[{},{"font":{"bold":true}},{"font":{"bold":true}},{"protection":{"locked":false}}]"#;
    let block = column(&[
        (Number(1.0), 2),
        (Number(2.0), 3),
        (Number(3.0), 4),
        (Number(4.0), 1),
    ]);

    let mut document = opened(sheets, more, &[("s1", "A1", block)]);

    let store = document.workbook.store();
    let styles = [0, 1, 2, 3].map(|row| store.get_cell(0, row, 0).style());
    assert_eq!(styles[0], styles[1]);
    assert_ne!(styles[0], styles[2]);
    let tabs = store.document().tabs().as_slice();
    let visibility: Vec<_> = tabs.iter().map(|tab| tab.visibility).collect();
    assert_eq!(
        visibility,
        [SheetVisibility::Visible, SheetVisibility::Hidden]
    );

    for (cell, refusal) in [("A1", Some(ProblemCode::ProtectedSheet)), ("A3", None)] {
        let edit = format!(r#"[{{"action":"writeCells","target":"Data!{cell}","values":5}}]"#);
        let edits = edits_from_json(&edit).unwrap();
        let result = document.workbook.edit(edits, &EditOptions::default());
        let code = result.problems.first().map(|problem| problem.code);
        assert_eq!(code, refusal, "{cell}");
    }
}

/// The protection locks the tabs, and still they get their look and order.
#[test]
fn a_protected_workbook_opens_with_its_tabs_and_keeps_them() {
    let sheets = r##"{"sheetId":"s1","name":"Data","tabColor":"#00b050"},{"sheetId":"s2","name":"Board","kind":"dashboard","visibility":"hidden"}"##;
    let more = r#","settings":{"protection":{"locksSheets":true}}"#;

    let mut document = opened(sheets, more, &[]);

    let tabs = document.workbook.store().document().tabs().as_slice();
    let looks: Vec<_> = tabs
        .iter()
        .map(|tab| (tab.kind, tab.visibility, tab.color.is_some()))
        .collect();
    let expected = [
        (SheetKind::Worksheet, SheetVisibility::Visible, true),
        (SheetKind::Dashboard, SheetVisibility::Hidden, false),
    ];
    assert_eq!(looks, expected);
    let add = edits_from_json(r#"[{"action":"addSheet","sheetName":"New"}]"#).unwrap();
    let result = document.workbook.edit(add, &EditOptions::default());
    assert_eq!(result.problems[0].code, ProblemCode::ProtectedWorkbook);
}

#[test]
fn what_cannot_be_a_workbook_here_is_refused_by_name() {
    let far = |cells: &str| format!(r#"{{"sheetId":"s1","name":"Data","cells":[{cells}]}}"#);
    let one = || column(&[(Number(1.0), 0)]);
    let wide = [("s1", "XFD1", one()), ("s1", "A1048576", one())];
    let too_large = opening(&far(r#""XFD1","A1048576""#), "", &wide).unwrap_err();
    assert_eq!(too_large.code, ProblemCode::FileTooLarge);
    assert!(too_large.message.contains("Data"), "{too_large:?}");

    let to_come = r#"{"sheetId":"s1","name":"Data","rowsToCome":[{"firstIndex":1,"lastIndex":9}]}"#;
    let not_yet = opening(to_come, "", &[]).unwrap_err();
    assert!(not_yet.message.contains("rows to come"), "{not_yet:?}");

    // Only a note lies that far out, so the cells decide.
    let with_note = r#"{"sheetId":"s1","name":"Data","cells":["A1048576"],"objects":[
        {"type":"note","object":{"id":"n1","cell":"XFD1","text":"Paid"}}]}"#;
    let document = opened(with_note, "", &[("s1", "A1048576", one())]);
    assert_eq!(number(&document, 0, 1_048_575, 0), 1.0);
}
