//! A file's formulas wait as text until something needs more than their saved results.

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset, CellSource, EditOptions,
    FormulasRead, NewFormula, Problem, ProblemCode, SheetArea, SheetId,
};

use super::{edits_from_json, make, write, Workbook};
use crate::cells::StyledCell;
use crate::files::xlsx::export_tests::saved_sheet;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{Calculation, RowBlock, SheetLoad, UnreadFormulas};
use crate::store::view::{ViewMemory, ViewedPart, ViewedValue};
use crate::store::CellStore;
use crate::types::{KIND_EMPTY, KIND_NUMBER, KIND_STRING};

#[derive(Clone, Copy)]
enum Saved {
    Nothing,
    Number(f64),
    Text(&'static str),
}

/// Fills the first row of a sheet, without reading a formula.
fn store_with(row: &[(Saved, Option<(&str, Calculation)>)]) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 4);
    store.set_sheet_name(sheet, "s1", "Data");

    let mut load = SheetLoad::new(1_000);
    let mut block = RowBlock::default();
    let mut formulas = UnreadFormulas::default();
    for (column, (saved, formula)) in (0..).zip(row) {
        let (kind, payload) = match saved {
            Saved::Nothing => (KIND_EMPTY, 0),
            Saved::Number(number) => (KIND_NUMBER, number.to_bits()),
            Saved::Text(text) => (KIND_STRING, load.text(text)),
        };
        block.push_cell(StyledCell {
            kind,
            payload,
            style: 0,
        });
        if let Some((text, calculation)) = formula {
            formulas.push((0, column), text, *calculation);
        }
    }
    block.end_row();
    load.append(block).unwrap();
    store
        .store_sheet(SheetHandle::from_raw(sheet), load, formulas, &[0])
        .unwrap();
    store
}

/// A1 is 2. B1 doubles it, and its saved result is out of date. C1 adds 1, without a saved result.
/// D1 is a text that looks like a number. E1 and F1 read another program's data, and only E1 has a
/// saved result.
fn opened() -> Workbook {
    let own = |text| Some((text, Calculation::OldStyle));
    let outside = |text| Some((text, Calculation::Outside));
    super::workbook_of(store_with(&[
        (Saved::Number(2.0), None),
        (Saved::Number(99.0), own("A1*2")),
        (Saved::Nothing, own("A1+1")),
        (Saved::Text("12"), own("TEXT(12,\"0\")")),
        (Saved::Number(7.0), outside("RTD(\"a\",,\"b\")")),
        (Saved::Nothing, outside("RTD(\"a\",,\"c\")")),
    ]))
}

fn shown(workbook: &Workbook) -> Vec<(ViewedValue, String)> {
    let part = ViewedPart {
        sheet_id: SheetId::new("s1").unwrap(),
        rows: vec![Row::new(0).unwrap()],
        columns: (0..6).map(|column| Col::new(column).unwrap()).collect(),
    };
    let mut memory = ViewMemory::default();
    let views = workbook.view(&[part], &mut memory).unwrap();
    let mut start = 0;
    let cells = views[0].cells.iter().map(|cell| {
        let end = usize::try_from(cell.text_end).unwrap();
        let text = views[0].texts[start..end].to_owned();
        start = end;
        (cell.value, text)
    });
    cells.collect()
}

fn typed(workbook: &mut Workbook, column: u32) -> String {
    let at = CellPos {
        row: Row::new(0).unwrap(),
        col: Col::new(column).unwrap(),
    };
    let cells = SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: Area::new(at, at),
    };
    format!("{:?}", workbook.typed_content(&cells).unwrap())
}

fn codes(problems: &[Problem]) -> Vec<ProblemCode> {
    problems.iter().map(|problem| problem.code).collect()
}

const UNREADABLE: [(ViewedValue, &str); 2] = [
    (ViewedValue::Number(7.0), "7"),
    (ViewedValue::Text, "=RTD(\"a\",,\"c\")"),
];

fn with_unreadable(readable: [(ViewedValue, &str); 4]) -> Vec<(ViewedValue, String)> {
    let all = readable.into_iter().chain(UNREADABLE);
    all.map(|(value, text)| (value, text.to_owned())).collect()
}

#[test]
fn showing_cells_reads_no_formula() {
    let workbook = opened();
    for _ in 0..2 {
        let cells = shown(&workbook);
        assert_eq!(cells[1], (ViewedValue::Number(99.0), "99".to_owned()));
        assert_eq!(cells[2], (ViewedValue::Waiting, String::new()));
        assert_eq!(cells[3], (ViewedValue::Text, "12".to_owned()));
        assert_eq!(cells[5].0, ViewedValue::Waiting);
    }
    assert!(workbook.store.shown().has_unread_formulas());
}

#[test]
fn an_edit_reads_the_formulas_first() {
    let mut workbook = opened();
    let result = write(&mut workbook, "Data!A1", "[[3]]");

    assert_eq!(codes(&result.problems), []);
    assert!(!workbook.store.shown().has_unread_formulas());
    let readable = [
        (ViewedValue::Number(3.0), "3"),
        (ViewedValue::Number(6.0), "6"),
        (ViewedValue::Number(4.0), "4"),
        (ViewedValue::Text, "12"),
    ];
    assert_eq!(shown(&workbook), with_unreadable(readable));

    // A formula of its own can be overwritten, and the undo brings it back.
    make(
        &mut workbook,
        r#"{"action":"clearCells","target":"Data!B1"}"#,
    );
    workbook.undo(&super::UndoOptions::default());
    write(&mut workbook, "Data!A1", "[[5]]");
    assert_eq!(shown(&workbook)[1].0, ViewedValue::Number(10.0));
}

#[test]
fn a_check_sees_the_formulas_as_an_edit_does() {
    let edits = r#"[{"action":"copyCells","source":"Data!B1","target":"Data!G1"}]"#;
    let mut workbook = opened();
    workbook.check(edits_from_json(edits).unwrap(), &EditOptions::default());
    assert!(!workbook.store.shown().has_unread_formulas());

    make(&mut workbook, &edits[1..edits.len() - 1]);
    assert!(typed(&mut workbook, 6).contains("F1*2"));
}

/// Nobody changed the workbook, so an edit that was planned before still holds.
#[test]
fn a_page_hears_from_its_next_call_that_a_check_has_read_the_formulas() {
    let mut workbook = opened();
    let version = workbook.version();
    assert!(matches!(workbook.read_formulas(1), FormulasRead::Some));

    workbook.check(Vec::new(), &EditOptions::default());
    assert_eq!(workbook.version(), version);
    assert_eq!(shown(&workbook)[1].0, ViewedValue::Number(4.0));
    assert!(matches!(workbook.read_formulas(1), FormulasRead::All(_)));
}

#[test]
#[should_panic(expected = "read them first")]
fn an_old_question_stops_while_formulas_wait() {
    let workbook = opened();
    shown(&workbook);
    assert_eq!(workbook.store().formula_source(0, 0, 1), None);
}

#[test]
fn an_old_question_is_answered_once_the_formulas_are_read() {
    let mut workbook = opened();
    workbook.formula_problems();
    let formula = workbook.store().formula_source(0, 0, 1);
    assert_eq!(formula.as_deref(), Some("=A1*2"));
}

#[test]
fn a_file_saved_right_after_opening_has_its_formulas() {
    let mut workbook = opened();
    let saved = saved_sheet(workbook.store_for_old_calls(), 0);
    for formula in ["<f>A1*2</f>", "<f>A1+1</f>"] {
        assert!(saved.contains(formula), "{formula} isn't in {saved}");
    }
}

/// Without this, a file that is saved right after it was opened would lose all its formulas.
#[test]
fn what_was_typed_is_the_formula_and_not_its_saved_result() {
    let mut workbook = opened();
    assert!(typed(&mut workbook, 1).contains("A1*2"));
    assert!(typed(&mut workbook, 2).contains("A1+1"));
}

#[test]
fn formulas_that_cannot_be_read_are_named_however_often_somebody_asks() {
    // That of E1, which keeps its saved result, and that of F1, which shows its text.
    let expected = [ProblemCode::OutsideFormulaNotLoaded; 2];
    let mut workbook = opened();
    let first = workbook.formula_problems();
    assert_eq!(codes(&first), expected);
    assert_eq!(codes(&workbook.formula_problems()), expected);

    // Also when an edit read them before.
    let mut edited = opened();
    write(&mut edited, "Data!A1", "[[3]]");
    assert_eq!(
        format!("{:?}", edited.formula_problems()),
        format!("{first:?}")
    );
}

/// Two cells in a row: a formula with its saved result, and another cell.
fn block(formula: &str, saved: f64, beside: f64) -> CellBlock {
    block_filling(None, formula, saved, beside)
}

fn block_filling(
    held_spill: Option<BlockSize>,
    formula: &str,
    saved: f64,
    beside: f64,
) -> CellBlock {
    let size = BlockSize {
        rows: std::num::NonZeroU32::MIN,
        columns: std::num::NonZeroU32::new(2).unwrap(),
    };
    let mut block = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    let text = block.add_text(formula).unwrap();
    let new = NewFormula {
        text,
        held_spill,
        saved: Some(CellSource::Number(saved)),
    };
    let own = block.add_formula(new).unwrap();
    let [first, second] = [0, 1].map(|column| CellOffset { row: 0, column });
    block.set_content(first, CellSource::Formula(own)).unwrap();
    block
        .set_content(second, CellSource::Number(beside))
        .unwrap();
    block.set_style(second, 1).unwrap();
    block.finish()
}

#[test]
fn blocks_of_a_document_bring_their_formulas_and_formats() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 4);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut load = SheetLoad::new(1_000);
    let mut formulas = UnreadFormulas::default();
    // The later place comes first, as it can in a document.
    for (column, own) in [
        (2, block("=B1*10", 50.0, 6.0)),
        (0, block("=D1+1", 99.0, 5.0)),
    ] {
        load.place_block((0, column), &own, &mut formulas).unwrap();
    }
    store
        .store_sheet(SheetHandle::from_raw(sheet), load, formulas, &[0, 3])
        .unwrap();

    let numbers = |store: &CellStore| [0, 1, 2, 3].map(|column| store.get_cell(0, 0, column).num());
    assert_eq!(numbers(&store), [99.0, 5.0, 50.0, 6.0]);
    assert!(store.saved_results_hold());
    store.bind_formulas();
    assert_eq!(numbers(&store), [7.0, 5.0, 50.0, 6.0]);
    assert_eq!(
        [0, 1].map(|column| store.get_cell(0, 0, column).style()),
        [0, 3]
    );
}

/// The store doesn't take the results of the other cells yet, so they would look blank.
#[test]
fn saved_results_of_a_formula_that_fills_more_cells_do_not_hold() {
    let holds = |rows: u32, is_array: bool| {
        let area = BlockSize::new(rows, 1).unwrap();
        let mut block = CellBlockBuilder::new(BlockSize::ONE_CELL, BlockParts::Content).unwrap();
        let text = block.add_text("=D1:D3*2").unwrap();
        let new = NewFormula {
            text,
            held_spill: (!is_array).then_some(area),
            saved: Some(CellSource::Number(2.0)),
        };
        let own = block.add_formula(new).unwrap();
        if is_array {
            block.set_array_area(own, area).unwrap();
        }
        let first = CellOffset { row: 0, column: 0 };
        block.set_content(first, CellSource::Formula(own)).unwrap();

        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 4);
        store.set_sheet_name(sheet, "s1", "Data");
        let mut load = SheetLoad::new(1_000);
        let mut formulas = UnreadFormulas::default();
        load.place_block((0, 0), &block.finish(), &mut formulas)
            .unwrap();
        store
            .store_sheet(SheetHandle::from_raw(sheet), load, formulas, &[0])
            .unwrap();
        store.saved_results_hold()
    };

    for is_array in [false, true] {
        assert!(holds(1, is_array), "array: {is_array}");
        assert!(!holds(3, is_array), "array: {is_array}");
    }
}

#[test]
fn the_whole_state_is_not_written_while_formulas_wait() {
    let mut store = store_with(&[
        (Saved::Number(2.0), None),
        (Saved::Number(99.0), Some(("A1*2", Calculation::OldStyle))),
        (Saved::Number(98.0), Some(("B1*2", Calculation::OldStyle))),
    ]);
    let is_refused = |store: &CellStore| {
        let whole = store.memory_state().is_err();
        assert_eq!(whole, store.memory_state_piece(0).is_err());
        whole
    };

    assert!(is_refused(&store));
    assert!(store.bind_some(1));
    assert!(is_refused(&store));
    store.bind_formulas();
    assert!(!is_refused(&store));
}

#[test]
fn reading_in_parts_ends_like_reading_all_at_once() {
    let mut store = store_with(&[
        (Saved::Number(2.0), None),
        (Saved::Number(99.0), Some(("A1*2", Calculation::OldStyle))),
        (Saved::Number(98.0), Some(("B1*2", Calculation::OldStyle))),
        (Saved::Number(97.0), Some(("C1*2", Calculation::OldStyle))),
    ]);
    let numbers = |store: &CellStore| [1, 2, 3].map(|column| store.get_cell(0, 0, column).num());

    assert!(store.bind_some(1));
    assert!(store.bind_some(1));
    assert_eq!(numbers(&store), [99.0, 98.0, 97.0]);
    assert!(!store.bind_some(1));
    assert_eq!(numbers(&store), [4.0, 8.0, 16.0]);
    assert!(!store.bind_some(1));
}

#[test]
fn saved_results_hold_only_when_each_is_there_and_none_changes_by_itself() {
    let holds = |saved, text| {
        store_with(&[
            (Saved::Number(2.0), None),
            (saved, Some((text, Calculation::OldStyle))),
        ])
        .saved_results_hold()
    };

    assert!(holds(Saved::Number(4.0), "A1*2"));
    assert!(!holds(Saved::Nothing, "A1*2"));
    for text in ["TODAY()", "A1+NOW()", "RAND()", "INDIRECT(\"A1\")"] {
        assert!(!holds(Saved::Number(4.0), text), "{text}");
    }
    // Not a call.
    assert!(holds(Saved::Text("TODAY()"), "\"TODAY()\""));
}

/// Its own cell has a saved result, and nobody saved what the cell below shows.
#[test]
fn a_formula_that_fills_more_cells_has_to_be_calculated() {
    for (rows, holds) in [(1, true), (2, false)] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 4);
        store.set_sheet_name(sheet, "s1", "Data");
        let mut load = SheetLoad::new(1_000);
        let mut formulas = UnreadFormulas::default();
        let spill = block_filling(BlockSize::new(rows, 1), "=SEQUENCE(2)", 1.0, 5.0);
        load.place_block((0, 0), &spill, &mut formulas).unwrap();
        store
            .store_sheet(SheetHandle::from_raw(sheet), load, formulas, &[0, 3])
            .unwrap();

        assert_eq!(store.saved_results_hold(), holds, "{rows}");
    }
}
