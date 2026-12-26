use std::io::Cursor;

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{FileProblems, ProblemCode};
use sheetwrite_xlsx::{Limits, LinkedWorkbook};

use super::linked_workbooks::LinkedWorkbooks;
use super::test_workbook::{write_workbook, write_workbook_with, Extras, MAIN};
use super::{FoundValue, ImportError, ImportOptions, LoadedWorkbook};
use crate::cells::{payload_num, payload_str_id};
use crate::families::Module;
use crate::formula_rewrite::translate_formula;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::LoadRefusal;
use crate::store::CellStore;
use crate::types::{FormulaError, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER, KIND_STRING};

mod tables;

fn read(file: Vec<u8>, filled_cells_max: usize) -> Result<LoadedWorkbook, ImportError> {
    let options = ImportOptions {
        filled_cells_max,
        limits: Limits::default(),
        keeps_markup: true,
    };
    LoadedWorkbook::read(Cursor::new(file), &options)
}

pub(super) struct Opened {
    pub(super) sheets: Vec<u32>,
    pub(super) problems: Vec<FileProblems>,
}

/// Creates the sheets as the grid does, then fills them.
fn open(workbook: LoadedWorkbook, store: &mut CellStore, styles: &[u32]) -> Opened {
    let names = workbook.sheet_names();
    let sized = names
        .zip(workbook.sheet_sizes())
        .zip(workbook.cell_counts());
    let mut sheets = Vec::new();
    for (index, ((name, (rows, columns)), cells)) in sized.enumerate() {
        let sheet = store.add_sheet_for(columns, rows, Some(cells)).unwrap();
        assert!(store.set_sheet_name(sheet.raw(), &format!("sheet-{}", index + 1), name));
        let holders: Vec<_> = workbook.sheets[index].spill_holders().collect();
        store.open_spill_holders(sheet, &holders);
        sheets.push(sheet.raw());
    }

    let targets: Vec<_> = sheets.iter().copied().map(Some).collect();
    let filled = workbook.fill(store, &targets, styles);
    Opened {
        sheets,
        problems: filled.expect("the cells fit"),
    }
}

/// Each with its cell, or its text without one.
pub(super) fn problems(attached: &Opened) -> Vec<(ProblemCode, String)> {
    let all = attached.problems.iter().flat_map(FileProblems::as_slice);
    all.map(|problem| {
        let place = problem.location.as_ref().map(ToString::to_string);
        (
            problem.code,
            place.unwrap_or_else(|| problem.message.clone()),
        )
    })
    .collect()
}

fn unreadable(cell: &str) -> (ProblemCode, String) {
    (ProblemCode::FormulaNotLoaded, format!("Sheet1!{cell}"))
}

pub(super) fn load(file: Vec<u8>) -> (CellStore, Opened) {
    let workbook = read(file, 1_000_000).expect("the workbook is sound");
    let mut store = CellStore::new();
    let attached = open(workbook, &mut store, &[]);
    (store, attached)
}

fn load_sheets(sheets: &[&str]) -> (CellStore, Vec<u32>) {
    let (store, attached) = load(write_workbook(sheets));
    assert_eq!(problems(&attached), []);
    (store, attached.sheets)
}

pub(super) fn shown(store: &CellStore, sheet: u32, row: usize, column: usize) -> String {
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

pub(super) fn formula(store: &CellStore, sheet: u32, row: usize, column: usize) -> Option<String> {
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

/// `A1:A$4` is `A4:A5` four rows down. With its ends the wrong way round, some functions didn't
/// come to an end.
#[test]
fn a_shared_formula_calculates_like_the_same_one_written_out() {
    let formulas = [
        "SUM(A1:A$4)",
        "ROWS(A1:A$4)",
        "INDEX(A1:A$4,1)",
        "SUMPRODUCT(A1:A$4)",
        "COUNTIF(Sheet1!A1:A$4,\"&gt;4\")",
        "COLUMNS($B1:F1)+SUM($A1:$C1)",
    ];
    let rows = |cell: &dyn Fn(u32) -> String| -> String {
        let row = |row| {
            let formula = cell(row);
            format!("<row r=\"{row}\"><c r=\"A{row}\"><v>{row}</v></c>{formula}</row>")
        };
        (1..=6).map(row).collect()
    };

    for text in formulas {
        let shared = rows(&|row| match row {
            1 => format!("<c r=\"F1\"><f t=\"shared\" si=\"0\" ref=\"F1:F6\">{text}</f></c>"),
            _ => format!("<c r=\"F{row}\"><f t=\"shared\" si=\"0\"/></c>"),
        });
        let written = rows(&|row| {
            let moved = translate_formula(&format!("={text}"), row.cast_signed() - 1, 0);
            format!("<c r=\"F{row}\"><f>{}</f></c>", &moved[1..])
        });

        let (one, other) = (load_sheets(&[&shared]), load_sheets(&[&written]));
        for row in 0..6 {
            let value = shown(&one.0, one.1[0], row, 5);
            assert_eq!(value, shown(&other.0, other.1[0], row, 5), "{text}");
            let source = formula(&one.0, one.1[0], row, 5);
            assert_eq!(source, formula(&other.0, other.1[0], row, 5), "{text}");
        }
    }
}

#[test]
fn keeps_the_value_of_a_shared_formula_whose_first_cell_is_missing() {
    let (store, attached) = load(write_workbook(&[
        "<row r=\"1\"><c r=\"A1\"><f t=\"shared\" si=\"3\"/><v>8</v></c></row>",
    ]));

    assert_eq!(shown(&store, attached.sheets[0], 0, 0), "8");
    assert_eq!(formula(&store, attached.sheets[0], 0, 0), None);
    let problem = unreadable("A1");
    assert_eq!(problems(&attached), [problem]);
}

#[test]
fn keeps_the_value_of_a_formula_it_cannot_read() {
    let (store, attached) = load(write_workbook(&[
        "<row r=\"1\"><c r=\"A1\"><f>1+</f><v>8</v></c></row>\
         <row r=\"2\"><c r=\"B2\"><f>SUM(</f></c><c r=\"C2\"><f>A1*2</f></c></row>",
    ]));

    let sheet = attached.sheets[0];
    assert_eq!(shown(&store, sheet, 0, 0), "8");
    assert_eq!(formula(&store, sheet, 0, 0), None);
    assert_eq!(formula(&store, sheet, 1, 1).as_deref(), Some("=SUM("));
    assert_eq!(shown(&store, sheet, 1, 2), "16");
    let expected = [unreadable("A1"), unreadable("B2")];
    assert_eq!(problems(&attached), expected);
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

fn array(cell: &str, area: &str, formula: &str) -> String {
    format!("<c r=\"{cell}\" cm=\"1\"><f t=\"array\" ref=\"{area}\">{formula}</f><v>0</v></c>")
}

fn size(store: &CellStore, sheet: u32) -> (usize, usize) {
    let cells = &store.sheets[SheetHandle::from_raw(sheet)].cells;
    (cells.row_count(), cells.n_cols())
}

/// The second spill is as long as the first, which gets its room only after the load.
#[test]
fn a_sheet_grows_for_its_spills() {
    let first = array("A1", "A1:A2", "SEQUENCE(4)");
    let second = array("C1", "C1", "TRANSPOSE(_xlfn.ANCHORARRAY(A1))");
    let (store, sheets) = load_sheets(&[
        &format!("<row r=\"1\">{first}{second}</row>"),
        "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>",
    ]);

    assert_eq!(shown(&store, sheets[0], 3, 0), "4");
    assert_eq!(shown(&store, sheets[0], 0, 5), "4");
    assert_eq!(size(&store, sheets[0]), (4, 6));
    assert_eq!(size(&store, sheets[1]), (1, 1));
}

/// B1 comes first, so it gets B2 unless the file says that A2 had it.
#[test]
fn a_spill_keeps_the_cells_that_it_had_in_the_file() {
    let rows = |b1: &str, a2: &str| {
        format!(
            "<row r=\"1\"><c r=\"B1\" t=\"e\"><f t=\"array\" ref=\"{b1}\">SEQUENCE(3)</f><v>{}</v></c></row>\
             <row r=\"2\"><c r=\"A2\" t=\"e\"><f t=\"array\" ref=\"{a2}\">SEQUENCE(1,3)</f><v>{}</v></c></row>",
            if b1 == "B1" { "#SPILL!" } else { "#N/A" },
            if a2 == "A2" { "#SPILL!" } else { "#N/A" },
        )
    };

    for (b1, a2, holders, expected) in [
        ("B1", "A2:C2", vec![(1, 0)], ["#SPILL!", "1", "2"]),
        ("B1:B3", "A2", vec![], ["1", "#SPILL!", "2"]),
        ("B1", "A2", vec![], ["1", "#SPILL!", "2"]),
    ] {
        let file = write_workbook(&[&rows(b1, a2)]);
        let workbook = read(file.clone(), 1000).unwrap();
        assert_eq!(workbook.spill_holders(0).collect::<Vec<_>>(), holders);

        let (store, attached) = load(file);
        let shown_at = |row, column| shown(&store, attached.sheets[0], row, column);
        assert_eq!(
            [shown_at(0, 1), shown_at(1, 0), shown_at(1, 1)],
            expected,
            "{b1} {a2}"
        );
    }
}

#[test]
fn a_sheet_grows_for_no_spill_with_a_cell_in_its_way() {
    let spill = array("A1", "A1", "SEQUENCE(9)");
    let below = "<row r=\"2\"><c r=\"A2\"><v>7</v></c></row>";
    let (store, sheets) = load_sheets(&[&format!("<row r=\"1\">{spill}</row>{below}")]);

    assert_eq!(shown(&store, sheets[0], 0, 0), "#SPILL!");
    assert_eq!(size(&store, sheets[0]), (2, 1));
}

#[test]
fn a_spill_that_needs_too_many_cells_spoils_no_other_one() {
    let large = array("A1", "A1", "SEQUENCE(1048576)");
    let small = array("E1", "E1", "SEQUENCE(2)");
    let row = format!("<row r=\"1\">{large}{small}</row>");
    let (store, attached) = load(write_workbook(&[&row]));

    let sheet = attached.sheets[0];
    assert_eq!(shown(&store, sheet, 0, 0), "#SPILL!");
    assert_eq!(shown(&store, sheet, 1, 4), "2");
    assert_eq!(size(&store, sheet), (2, 5));
    let [(ProblemCode::SpillNeedsRoom, _)] = problems(&attached)[..] else {
        panic!("{:?}", problems(&attached));
    };
}

#[test]
fn a_loop_keeps_its_saved_values_when_its_sheet_grows() {
    let spill = array("A1", "A1", "SEQUENCE(3)");
    let circular = "<c r=\"B1\"><f ca=\"1\">C1</f><v>5</v></c>\
                    <c r=\"C1\"><f ca=\"1\">B1</f><v>5</v></c>";
    let (store, sheets) = load_sheets(&[&format!("<row r=\"1\">{spill}{circular}</row>")]);

    assert_eq!(shown(&store, sheets[0], 2, 0), "3");
    assert_eq!(shown(&store, sheets[0], 0, 1), "5");
}

#[test]
fn names_the_modules_that_a_spill_may_need() {
    let modules = |cells: &str| {
        let file = write_workbook(&[&format!("<row r=\"1\">{cells}</row>")]);
        read(file, 1_000).expect("sound").modules_for_spills()
    };
    let bessel = "<c r=\"B1\"><f>BESSELI(1,1)</f></c>";
    let always = Module::Array.bit() | Module::Math.bit();

    assert_eq!(modules(bessel), 0);
    let spill = array("A1", "A1", "_xlfn.SEQUENCE(B1)");
    let with_bessel = modules(&format!("{spill}{bessel}"));
    assert_eq!(with_bessel, always | Module::Engineering.bit());
}

#[test]
fn a_reference_too_far_away_reads_an_empty_cell() {
    let (store, attached) = load(write_workbook(&[
        "<row r=\"1\"><c r=\"A1\"><f>XFD1048576+1</f></c><c r=\"B1\"><f>D9+1</f></c></row>",
    ]));

    assert_eq!(shown(&store, attached.sheets[0], 0, 0), "1");
    assert_eq!(shown(&store, attached.sheets[0], 0, 1), "1");
    assert!(problems(&attached).is_empty());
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
    let rows =
        "<row r=\"1\"><c r=\"A1\" s=\"1\"><f>1+1</f></c><c r=\"B1\" s=\"1\"><v>2</v></c></row>";
    let file = write_workbook_with(
        &[rows],
        &Extras {
            cell_formats: "<cellXfs count=\"2\"><xf/><xf numFmtId=\"9\"/></cellXfs>",
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    for column in 0..2 {
        assert_eq!(store.get_cell(attached.sheets[0], 0, column).style(), 1);
    }
}

#[test]
fn only_cells_of_the_file_get_its_first_format() {
    let rows =
        "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row><row r=\"3\"><c r=\"C3\"><v>2</v></c></row>";
    let workbook = read(write_workbook(&[rows]), 1_000_000).expect("the workbook is sound");
    let mut store = CellStore::new();
    let attached = open(workbook, &mut store, &[7]);

    let sheet = attached.sheets[0];
    let cells = [(0, 0), (0, 1), (1, 1), (2, 2)];
    let styles = cells.map(|(row, column)| store.get_cell(sheet, row, column).style());
    assert_eq!(styles, [7, 0, 0, 7]);
}

/// The last column with a cell in it and the last row can't both be Excel's last ones.
#[test]
fn refuses_a_sheet_with_more_places_than_the_engine_numbers() {
    let first = "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>";
    let far_cells = [
        "<row r=\"1048576\"><c r=\"XFD1048576\"><v>1</v></c></row>",
        "<row r=\"1048576\"><c r=\"XFD1048576\"><f>1+1</f></c></row>",
    ];

    for far in far_cells {
        let refused = read(write_workbook(&[first, far]), 1000).unwrap_err();
        let ImportError::Sheet(name, LoadRefusal::TooManyCells { rows_that_fit }) = refused else {
            panic!("unexpected {refused:?}");
        };
        assert_eq!((name.as_str(), rows_that_fit), ("Sheet2", 262_143));
    }
}

#[test]
fn counts_the_filled_cells_of_all_sheets_and_not_the_empty_ones() {
    let two_cells = "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>\
         <row r=\"1048576\"><c r=\"T1048576\"><f>1+1</f></c></row>";
    let sheets = [two_cells; 3];

    let workbook = read(write_workbook(&sheets), 6).expect("six cells are allowed");
    let mut store = CellStore::new();
    let attached = open(workbook, &mut store, &[]);
    for sheet in attached.sheets {
        assert_eq!(store.get_cell(sheet, 1_048_575, 19).num(), 2.0);
    }

    let refused = read(write_workbook(&sheets), 5).unwrap_err();
    assert!(
        matches!(refused, ImportError::TooManyFilledCells),
        "{refused:?}"
    );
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
    assert_eq!(problems(&attached), []);
    let first: Vec<String> = (0..3)
        .map(|column| shown(&store, attached.sheets[0], 0, column))
        .collect();
    assert_eq!(first, ["5", "8", "#NAME?"]);
    assert_eq!(shown(&store, attached.sheets[1], 0, 1), "5");
}

/// An older Excel takes one value of a name for several cells: the one in the formula's row or
/// column. Excel shows that as `@`.
#[test]
fn an_old_formula_takes_one_value_of_a_name_for_several_cells() {
    let names = "<definedName name=\"Prices\">Sheet1!$A$1:$A$3</definedName>\
         <definedName name=\"Across\">Sheet1!$A$1:$C$1</definedName>\
         <definedName name=\"Block\">Sheet1!$A$1:$B$2</definedName>\
         <definedName name=\"Same\">Prices</definedName>\
         <definedName name=\"Moved\">OFFSET(Sheet1!$A$1,0,0,3,1)</definedName>\
         <definedName name=\"Rate\">Sheet1!$C$1</definedName>\
         <definedName name=\"Own\">Sheet1!$C$1</definedName>\
         <definedName name=\"Own\" localSheetId=\"1\">Sheet1!$A$1:$A$3</definedName>";
    let cases = [
        ("Prices", "=@Prices", "2"),
        ("prices*2", "=@prices*2", "4"),
        ("IF(A1=1,Prices,0)", "=@IF(A1=1,Prices,0)", "2"),
        ("SUM(Prices*2)", "=SUM(@Prices*2)", "4"),
        ("SUM(Prices)", "=SUM(Prices)", "6"),
        ("SUMPRODUCT(Prices*2)", "=SUMPRODUCT(Prices*2)", "12"),
        ("Block", "=@Block", "#VALUE!"),
        ("Same", "=@Same", "2"),
        ("Moved+1", "=@Moved+1", "3"),
        ("Sheet1!Prices", "=@Sheet1!Prices", "2"),
        ("Sheet2!Own", "=@Sheet2!Own", "2"),
        ("Own", "=Own", "7"),
        ("Rate*2", "=Rate*2", "14"),
        ("SUM(@Prices)", "=SUM(@Prices)", "2"),
    ];
    let row: String = cases
        .iter()
        .map(|(written, _, _)| format!("<c><f>{written}</f></c>"))
        .collect();
    let file = write_workbook_with(
        &[
            &format!(
                "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><v>5</v></c>\
                 <c r=\"C1\"><v>7</v></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"D2\"/>{row}</row>\
                 <row r=\"3\"><c r=\"A3\"><v>3</v></c></row>\
                 <row r=\"9\"><c r=\"A9\"><f>Prices</f></c><c r=\"B9\"><f>Across</f></c></row>"
            ),
            "<row r=\"3\"><c r=\"B3\"><f>Own</f></c></row>",
        ],
        &Extras {
            names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(problems(&attached), []);
    let sheet = attached.sheets[0];
    for (column, (written, text, value)) in (4..).zip(cases) {
        assert_eq!(formula(&store, sheet, 1, column).as_deref(), Some(text));
        assert_eq!(shown(&store, sheet, 1, column), value, "{written}");
    }
    assert_eq!(shown(&store, sheet, 8, 0), "#VALUE!");
    assert_eq!(shown(&store, sheet, 8, 1), "5");
    assert_eq!(shown(&store, attached.sheets[1], 2, 1), "3");
}

#[test]
fn a_shared_formula_takes_one_value_of_a_name_in_every_cell() {
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
             <c r=\"B1\"><f t=\"shared\" si=\"0\" ref=\"B1:B2\">Prices+A1</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><f t=\"shared\" si=\"0\"/></c></row>",
        ],
        &Extras {
            names: "<definedName name=\"Prices\">Sheet1!$A$1:$A$2</definedName>",
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(formula(&store, sheet, 1, 1).as_deref(), Some("=@Prices+A2"));
    assert_eq!(shown(&store, sheet, 0, 1), "2");
    assert_eq!(shown(&store, sheet, 1, 1), "4");
}

#[test]
fn an_array_formula_keeps_every_value_of_a_name() {
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
             <c r=\"B1\" cm=\"1\"><f t=\"array\" ref=\"B1:B2\">Prices</f></c>\
             <c r=\"C1\"><f t=\"array\" ref=\"C1\">SUM(Prices*2)</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>2</v></c></row>"],
        &Extras {
            names: "<definedName name=\"Prices\">Sheet1!$A$1:$A$2</definedName>",
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(formula(&store, sheet, 0, 1).as_deref(), Some("=Prices"));
    assert_eq!(shown(&store, sheet, 1, 1), "2");
    assert_eq!(shown(&store, sheet, 0, 2), "6");
}

/// Binding each name on its own goes through all others every time: minutes for these.
#[test]
fn many_names_load_in_one_pass() {
    let names: String = (1..=20_000)
        .map(|row| format!("<definedName name=\"N_{row}\">Sheet1!$A$1*{row}</definedName>"))
        .collect();
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>2</v></c><c r=\"B1\"><f>N_20000</f></c></row>"],
        &Extras {
            names: &names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(problems(&attached), []);
    assert_eq!(shown(&store, attached.sheets[0], 0, 1), "40000");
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
        problems(&attached),
        [(
            ProblemCode::NameNotLoaded,
            "The name _xlnm.Criteria can't be used here.".to_owned()
        )]
    );
    let sheet = attached.sheets[0];
    let area = store.named_formula_source("Print_Area", sheet.cast_signed());
    assert_eq!(area.as_deref(), Some("=Sheet1!$A$1:$A$900"));
    assert_eq!(
        store.sheets[SheetHandle::from_raw(sheet)].cells.row_count(),
        1
    );
}

/// Both would be `[Budget 2024.xlsx]` in formulas.
#[test]
fn two_linked_workbooks_with_one_name_do_not_mix() {
    let link = |value| {
        format!(
            "<sheetNames><sheetName val=\"Annual\"/></sheetNames><sheetDataSet>\
             <sheetData sheetId=\"0\"><row r=\"1\"><cell r=\"A1\"><v>{value}</v></cell></row>\
             </sheetData></sheetDataSet>"
        )
    };
    let (first, second) = (link(10), link(20));
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><f>[1]Annual!A1+1</f><v>11</v></c>\
           <c r=\"B1\"><f>[2]Annual!A1+1</f><v>21</v></c>\
           <c r=\"C1\"><f>[1]Annual!D7+1</f><v>1</v></c></row>",
        ],
        &Extras {
            link: &first,
            second_link: &second,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let row = [0, 1, 2].map(|column| shown(&store, attached.sheets[0], 0, column));
    assert_eq!(row, ["11", "21", "1"]);
    let expected = [
        (
            ProblemCode::LinkedWorkbookNotLoaded,
            "Two linked workbooks have the same file name, so \
             file:///C:\\Old\\Budget%202024.xlsx can't be used."
                .to_owned(),
        ),
        (ProblemCode::OutsideFormulaNotLoaded, "Sheet1!B1".to_owned()),
    ];
    assert_eq!(problems(&attached), expected);
}

#[test]
fn a_spill_saved_as_one_cell_fills_the_blank_cells_beside_it() {
    let rows = "<row r=\"1\"><c r=\"A1\" cm=\"1\"><f t=\"array\" ref=\"A1\">\
         _xlfn.MAKEARRAY(2,2,_xlfn.LAMBDA(_xlpm.r,_xlpm.c,_xlpm.r*_xlpm.c))</f><v>1</v></c></row>\
         <row r=\"9\"><c r=\"F9\"><v>1</v></c></row>";

    let (store, attached) = load(write_workbook(&[rows]));
    let places = [(0, 0), (0, 1), (1, 0), (1, 1)];
    let filled = places.map(|(row, column)| shown(&store, attached.sheets[0], row, column));
    assert_eq!(filled, ["1", "2", "2", "4"]);
}

/// `INDIRECT` finds its cell only while calculating. The circular formula keeps its saved result.
#[test]
fn a_sheet_is_as_wide_as_its_column_settings() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f>INDIRECT(\"H1\")+2</f><v>2</v></c>\
         <c r=\"B1\"><f>B1+1</f><v>7</v></c><c r=\"C1\"><f>B1*2</f><v>14</v></c></row>";
    let extras = Extras {
        before_cells: "<cols><col min=\"8\" max=\"8\" width=\"12\"/></cols>",
        ..Extras::default()
    };

    let (store, attached) = load(write_workbook_with(&[rows], &extras));
    let results = [0, 1, 2].map(|column| shown(&store, attached.sheets[0], 0, column));
    assert_eq!(results, ["2", "7", "14"]);
}

/// Day 0 of such a workbook is 1 January 1904. Style 1 is a date, 2 elapsed hours, 0 no format.
#[test]
fn dates_that_count_from_1904_move_to_1900() {
    let rows = "<row r=\"1\"><c r=\"A1\" s=\"1\"><v>1</v></c><c r=\"B1\" s=\"2\"><v>1.5</v></c>\
         <c r=\"C1\"><v>1</v></c><c r=\"D1\" s=\"1\"><f>A1+30</f><v>31</v></c>\
         <c r=\"E1\"><f>A1=DATE(1904,1,2)</f><v>1</v></c><c r=\"F1\"><f>YEAR(Start)</f><v>1904</v></c>\
         <c r=\"G1\" s=\"1\"><f>G1</f><v>7</v></c></row>";
    let extras = Extras {
        cell_formats: "<numFmts><numFmt numFmtId=\"200\" formatCode=\"[h]:mm\"/></numFmts>\
             <cellXfs><xf/><xf numFmtId=\"14\"/><xf numFmtId=\"200\"/></cellXfs>",
        names: "<definedName name=\"Start\">Sheet1!$A$1</definedName>",
        settings: "date1904=\"1\"",
        ..Extras::default()
    };

    let (store, attached) = load(write_workbook_with(&[rows], &extras));
    let shown_cells = (0..7).map(|column| shown(&store, attached.sheets[0], 0, column));
    let expected = ["1463", "1.5", "1", "1493", "true", "1904", "1469"];
    assert_eq!(shown_cells.collect::<Vec<_>>(), expected);
}

/// The store has room for 20,000,000 cells on all sheets together.
#[test]
fn blank_columns_take_no_room_from_the_formulas_of_other_sheets() {
    let rows = "<row r=\"1\"><c r=\"B1\"><f>S500+1</f><v>1</v></c></row>";
    let extras = Extras {
        before_cells: "<cols><col min=\"1\" max=\"16384\" width=\"12\"/></cols>",
        ..Extras::default()
    };

    let (store, attached) = load(write_workbook_with(&[rows; 3], &extras));
    let results = attached
        .sheets
        .iter()
        .map(|sheet| shown(&store, *sheet, 0, 1));
    assert_eq!(results.collect::<Vec<_>>(), ["1", "1", "1"]);
    assert_eq!(problems(&attached), []);
}

/// A sheet of 16,384 columns and 100,000 rows would have too many cells.
#[test]
fn settings_for_all_columns_leave_the_room_that_formulas_need() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f>B100000+1</f><v>1</v></c></row>";
    let extras = Extras {
        before_cells: "<cols><col min=\"1\" max=\"16384\" width=\"12\"/></cols>",
        ..Extras::default()
    };

    let (store, attached) = load(write_workbook_with(&[rows], &extras));
    assert_eq!(shown(&store, attached.sheets[0], 0, 0), "1");
    assert_eq!(problems(&attached), []);
}

#[test]
fn an_unread_sheet_of_a_linked_workbook_is_no_blank_one() {
    let link = "<sheetNames><sheetName val=\"List\"/></sheetNames>\
         <sheetDataSet><sheetData sheetId=\"0\" refreshError=\"1\"/></sheetDataSet>";
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\" t=\"e\"><f>[1]List!B2</f><v>#REF!</v></c></row>"],
        &Extras {
            link,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(shown(&store, sheet, 0, 0), "#REF!");
    assert_eq!(
        formula(&store, sheet, 0, 0).as_deref(),
        Some("='[Budget 2024.xlsx]List'!B2")
    );
    assert_eq!(problems(&attached), []);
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
            link,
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
        Some("=@'Budget 2024.xlsx'!Total+1")
    );
    assert_eq!(shown(&store, sheet, 0, 1), "13");
    assert_eq!(
        problems(&attached),
        [(
            ProblemCode::LinkedValuesNotLoaded,
            "The saved values of [Budget 2024.xlsx]Far take too much space and were left out."
                .to_owned()
        )]
    );
}

/// Once with a sheet small enough to stay in blocks, once with one that goes to pages.
#[test]
fn gives_an_area_before_the_store_has_it() {
    for last_row in ["", "<row r=\"900000\"><c r=\"T900000\"><v>9</v></c></row>"] {
        let rows = format!(
            "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Region</v></c><c r=\"B1\"><v>2.5</v></c></row>\
             <row r=\"2\"><c r=\"A2\" t=\"b\"><v>1</v></c>\
             <c r=\"B2\"><f t=\"shared\" ref=\"B2:C2\" si=\"0\">B1*2</f><v>5</v></c>\
             <c r=\"C2\"><f t=\"shared\" si=\"0\"/><v>0</v></c></row>{last_row}"
        );
        let workbook = read(write_workbook(&[&rows]), 20_000_000).unwrap();
        let cell = |row, column| CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(column).unwrap(),
        };
        let area = Area::new(cell(0, 0), cell(1, 1));

        let expected_count = if last_row.is_empty() { 5 } else { 6 };
        assert_eq!(workbook.cell_counts().collect::<Vec<_>>(), [expected_count]);

        let mut cells = workbook.values_in(0, area);
        cells.sort_by_key(|cell| cell.at);
        let found: Vec<_> = cells
            .into_iter()
            .map(|cell| (cell.at, cell.value))
            .collect();
        assert_eq!(
            found,
            [
                ((0, 0), FoundValue::Text("Region".to_owned())),
                ((0, 1), FoundValue::Number(2.5)),
                ((1, 0), FoundValue::Bool(true)),
            ]
        );
    }
}

/// A pivot takes the cells it shows out of the sheet. Once in blocks, once in pages.
#[test]
fn takes_an_area_out_before_the_store_has_it() {
    for last_row in ["", "<row r=\"900000\"><c r=\"T900000\"><v>9</v></c></row>"] {
        let rows = format!(
            "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Region</v></c><c r=\"B1\"><v>2.5</v></c>\
             <c r=\"C1\"><v>4</v></c></row>\
             <row r=\"2\"><c r=\"A2\" s=\"0\"/>\
             <c r=\"B2\"><f t=\"shared\" ref=\"B2:C2\" si=\"0\">B1*2</f><v>5</v></c>\
             <c r=\"C2\"><f t=\"shared\" si=\"0\"/><v>0</v></c></row>{last_row}"
        );
        let mut workbook = read(write_workbook(&[&rows]), 20_000_000).unwrap();
        let cell = |row, column| CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(column).unwrap(),
        };
        let (area, beside) = (
            Area::new(cell(0, 0), cell(1, 1)),
            Area::new(cell(0, 2), cell(0, 2)),
        );
        assert!(workbook.has_formula_in(0, area));
        assert!(!workbook.has_formula_in(0, beside));

        workbook.clear(0, area);

        assert!(!workbook.has_formula_in(0, area));
        assert_eq!(workbook.values_in(0, area), []);
        let mut store = CellStore::new();
        let sheet = open(workbook, &mut store, &[]).sheets[0];
        for (row, column) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            assert_eq!(shown(&store, sheet, row, column), "");
            assert_eq!(formula(&store, sheet, row, column), None);
        }
        // Its formula was a copy of the one that is gone.
        assert_eq!(formula(&store, sheet, 1, 2).as_deref(), Some("=C1*2"));
        assert_eq!(shown(&store, sheet, 1, 2), "8");
    }
}

/// As the browser does it, where the grid creates the sheets.
#[test]
fn fills_sheets_that_are_there_already() {
    let file = write_workbook(&[
        "<row r=\"2\"><c r=\"C2\"><f>Sheet2!A1*2</f><v>1</v></c></row>",
        "<row r=\"1\"><c r=\"A1\"><v>4</v></c></row>",
        "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>left out</v></c></row>",
    ]);

    let mut store = CellStore::new();
    let sheets = ["Sheet1", "Sheet2"].map(|name| {
        let sheet = store.try_add_sheet(1, 1).unwrap().raw();
        assert!(store.set_sheet_name(sheet, name, name));
        sheet
    });
    let targets = [Some(sheets[0]), Some(sheets[1]), None];
    let filled = read(file, 1000).unwrap().fill(&mut store, &targets, &[0]);

    let found = filled.unwrap();
    assert!(found.iter().all(|list| list.as_slice().is_empty()));
    assert_eq!(shown(&store, sheets[0], 1, 2), "8");
    assert_eq!(
        formula(&store, sheets[0], 1, 2).as_deref(),
        Some("=Sheet2!A1*2")
    );
}

#[test]
fn a_copy_of_a_shared_formula_takes_the_text_of_the_first_cell() {
    let (store, sheets) = load_sheets(&[
        "<row r=\"1\"><c r=\"A1\"><v>3</v></c><c r=\"B1\"><f t=\"shared\" ref=\"B1:B2\" si=\"0\">A1*2</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>4</v></c><c r=\"B2\"><f t=\"shared\" si=\"0\">WRONG</f></c></row>",
    ]);

    assert_eq!(formula(&store, sheets[0], 1, 1).as_deref(), Some("=A2*2"));
    assert_eq!(shown(&store, sheets[0], 1, 1), "8");
}

#[test]
fn the_euro_add_in_is_a_function_and_its_name_in_quotes_stays() {
    let links = LinkedWorkbooks::new(&[Some(LinkedWorkbook {
        address: "file:///C:\\Library\\EUROTOOL.XLAM".to_owned(),
        sheets: Vec::new(),
        names: Vec::new(),
    })]);
    let spelled = links.spell("\"EUROTOOL.XLAM!EUROCONVERT(\"&[1]!EUROCONVERT(1,\"DEM\",\"EUR\")");
    assert_eq!(
        spelled.text,
        "\"EUROTOOL.XLAM!EUROCONVERT(\"&EUROCONVERT(1,\"DEM\",\"EUR\")"
    );
    assert!(!spelled.has_unread_link);
}

#[test]
fn tells_old_array_formulas_that_fill_several_cells() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:A2\">C1:C2</f><v>1</v></c>\
         <c r=\"B1\"><f t=\"array\" ref=\"B1\">SUM(C1:C2)</f><v>1</v></c>\
         <c r=\"D1\" cm=\"1\"><f t=\"array\" ref=\"D1:D2\">C1:C2</f><v>1</v></c></row>";
    let workbook = read(write_workbook(&[rows]), 1000).unwrap();
    assert_eq!(workbook.old_arrays(0), [(0, 0)]);
}
