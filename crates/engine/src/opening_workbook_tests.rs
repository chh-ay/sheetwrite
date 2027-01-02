use sheetwrite_base::{Axis, Lines};
use sheetwrite_document::{
    edits_from_json, from_json, BlockParts, BlockSize, CellBlockBuilder, CellOffset, CellSource,
    ColumnPatch, DocumentChanges, EditOptions, FormulasRead, LineRuns, NewFormula, OpenResult,
    OpenStatus, Opening, ProblemCode, SettingsChange, SheetId, SheetProtection, Style,
};
use sheetwrite_zip::{ArchiveWriter, Limits};

use crate::families::{set_resident_families, take_pending_families, Module};
use crate::files::document::EntryName;
use crate::opening_workbook::OpeningWorkbook;
use crate::store::CellStore;
use crate::workbook::Workbook;

const UNLOCKED: &str = r#"{"protection":{"locked":false}}"#;

/// The settings of the sheet with this id: it is protected, and its column C is unlocked.
fn protected(id: &str) -> DocumentChanges {
    let sheet_id = SheetId::new(id).unwrap();
    let protection: SheetProtection = from_json("{}").unwrap();
    let column: ColumnPatch = from_json(&format!(r#"{{"format":{UNLOCKED}}}"#)).unwrap();
    let third = Lines::new(Axis::Column, 2, 1).unwrap();
    let columns = LineRuns::new([(third, column)]).unwrap();
    DocumentChanges {
        settings: vec![
            (sheet_id.clone(), SettingsChange::Columns(columns)),
            (
                sheet_id,
                SettingsChange::Protection(Some(Box::new(protection))),
            ),
        ],
        ..DocumentChanges::default()
    }
}

fn refused_with(workbook: &mut Workbook, cell: &str) -> Option<ProblemCode> {
    let edit = format!(r#"[{{"action":"writeCells","target":"Data!{cell}","values":5}}]"#);
    let result = workbook.edit(edits_from_json(&edit).unwrap(), &EditOptions::default());
    result.problems.first().map(|problem| problem.code)
}

/// An input form: most of its open cells are blank.
#[test]
fn a_file_brings_its_locks_along() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");
    let style: Style = from_json(UNLOCKED).unwrap();
    let unlocked = store.add_style(style);
    store.set_number(sheet, 0, 0, 1.0, 0);
    store.set_number(sheet, 0, 1, 1.0, unlocked);
    store.clear_cell(sheet, 1, 0, unlocked);

    let mut opening = OpeningWorkbook::of_store(store, protected("s1"), Opening::new(1));
    assert_eq!(opening.advance().status, OpenStatus::Opened);
    let mut workbook = opening.take().unwrap();

    for (cell, is_open) in [
        ("A1", false),
        ("B1", true),
        ("A2", true),
        // Blank and without a format of their own.
        ("B2", false),
        ("C2", true),
        // Past the cells that the file has.
        ("A20", false),
        ("C20", true),
    ] {
        let expected = (!is_open).then_some(ProblemCode::ProtectedSheet);
        assert_eq!(refused_with(&mut workbook, cell), expected, "{cell}");
    }
    let undone = workbook.undo(&sheetwrite_document::UndoOptions::default());
    assert!(undone.problems.is_empty(), "{undone:?}");
}

#[test]
fn a_document_that_does_not_fit_gives_no_workbook() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_sheet_name(sheet, "s1", "Data");

    let mut opening = OpeningWorkbook::of_store(store, protected("s2"), Opening::new(1));

    let refused = opening.advance();
    assert_eq!(refused.status, OpenStatus::Refused);
    assert_eq!(refused.problems[0].code, ProblemCode::SheetNotFound);
    assert!(opening.take().is_none());
}

const HEAD: &str = r#"{"version":1,"sheets":[{"sheetId":"s1","name":"Orders","cells":["A1","A2"]}],"objectPieces":1}"#;
const NOTES: &str =
    r#"[{"sheetId":"s1","object":{"type":"note","object":{"id":"n1","cell":"A2","text":"Paid"}}}]"#;

fn one_cell(number: f64) -> Vec<u8> {
    let size = BlockSize::new(1, 1).unwrap();
    let mut block = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let first = CellOffset { row: 0, column: 0 };
    block
        .set_content(first, CellSource::Number(number))
        .unwrap();
    block.finish().to_bytes()
}

fn with_pieces(random: u64) -> OpeningWorkbook {
    let mut opening = OpeningWorkbook::of_pieces(CellStore::new(), HEAD, Opening::new(random));
    opening.add_cells("s1", "A2", &one_cell(2.0));
    opening.add_objects(NOTES);
    opening.add_cells("s1", "A1", &one_cell(1.0));
    opening
}

fn as_file() -> Vec<u8> {
    let mut writer = ArchiveWriter::new(Vec::new(), Limits::NONE);
    let cells = |block| EntryName::Cells { sheet: 0, block };
    for (name, bytes) in [
        (EntryName::Head, HEAD.as_bytes().to_vec()),
        (cells(0), one_cell(1.0)),
        (cells(1), one_cell(2.0)),
        (EntryName::Objects(0), NOTES.as_bytes().to_vec()),
    ] {
        let mut entry = writer.start(name.to_text()).unwrap();
        entry.write(&bytes).unwrap();
        writer = entry.finish().unwrap();
    }
    writer.finish().unwrap()
}

/// Returns the last answer, and how many calls said that something is left.
fn advance_to_the_end(opening: &mut OpeningWorkbook) -> (OpenResult, u32) {
    let mut unfinished = 0;
    loop {
        let answer = opening.advance();
        if answer.status != OpenStatus::Unfinished {
            return (answer, unfinished);
        }
        unfinished += 1;
    }
}

#[test]
fn pieces_and_a_file_open_as_the_same_workbook_step_by_step() {
    let of_file = OpeningWorkbook::of_file(CellStore::new(), as_file(), Opening::new(1));
    for mut opening in [with_pieces(1), of_file] {
        let (answer, unfinished) = advance_to_the_end(&mut opening);

        assert_eq!(answer.status, OpenStatus::Opened, "{:?}", answer.problems);
        assert!(unfinished >= 3, "{unfinished}");
        assert!(answer.saved_results_hold && answer.problems.is_empty());
        let workbook = opening.take().unwrap();
        assert_eq!(answer.version, Some(workbook.version()));
        let sheet = &answer.sheets[0];
        assert_eq!(
            (sheet.sheet, sheet.used_rows, sheet.used_columns),
            (0, 2, 1)
        );
        assert_eq!(workbook.store().get_cell(0, 1, 0).num(), 2.0);
        let notes = workbook.store().sheet_objects(0, "note").unwrap();
        assert!(notes.contains("Paid"), "{notes}");
    }
}

#[test]
fn the_answer_is_written_as_json() {
    let mut opening = with_pieces(1);
    assert_eq!(
        opening.advance().to_json(),
        r#"{"status":"unfinished","savedResultsHold":false,"sheets":[],"problems":[]}"#
    );
    let (opened, _) = advance_to_the_end(&mut opening);
    assert_eq!(
        opened.to_json(),
        r#"{"status":"opened","version":"0000000000000001-0","savedResultsHold":true,"sheets":[{"sheetId":"s1","name":"Orders","sheet":0,"usedRows":2,"usedColumns":1}],"problems":[]}"#
    );
}

/// In the browser, some objects are read by code that comes later.
#[test]
fn an_object_whose_code_is_missing_says_so_and_opens_afterwards() {
    let head = r#"{"version":1,"sheets":[{"sheetId":"s1","name":"Data"}],"objects":[{"type":"savedQuery","object":{"id":"q1","name":"Signups","source":{"host":{"sourceId":"form","columns":[{"id":"a","name":"A","type":"text"}]}},"steps":[]}}]}"#;
    let open = || {
        let mut opening = OpeningWorkbook::of_pieces(CellStore::new(), head, Opening::new(1));
        advance_to_the_end(&mut opening).0
    };

    set_resident_families(0);
    let refused = open();
    let asked_for = take_pending_families();
    set_resident_families(u32::MAX);

    assert_eq!(refused.problems[0].code, ProblemCode::CodeNotLoaded);
    assert_eq!(asked_for, Module::Objects.bit());
    assert_eq!(open().status, OpenStatus::Opened);
}

#[test]
fn formulas_are_read_in_parts_and_objects_before_them() {
    let mut block =
        CellBlockBuilder::new(BlockSize::new(3, 1).unwrap(), BlockParts::Content).unwrap();
    for row in 0..3 {
        let text = block.add_text("=1+1").unwrap();
        let formula = block
            .add_formula(NewFormula {
                text,
                held_spill: None,
                saved: Some(CellSource::Number(9.0)),
            })
            .unwrap();
        let at = CellOffset { row, column: 0 };
        block.set_content(at, CellSource::Formula(formula)).unwrap();
    }
    let head = HEAD.replace(r#""A1","A2""#, r#""A1""#);
    let mut opening = OpeningWorkbook::of_pieces(CellStore::new(), &head, Opening::new(1));
    opening.add_cells("s1", "A1", &block.finish().to_bytes());
    opening.add_objects(NOTES);
    advance_to_the_end(&mut opening);
    let mut workbook = opening.take().unwrap();

    assert!(workbook.sheet_objects(0, "note").unwrap().contains("Paid"));
    assert_eq!(workbook.read_formulas(2), FormulasRead::Some);
    let all = workbook.read_formulas(2);
    assert_eq!(all.to_json(), r#"{"isFinished":true,"problems":[]}"#);
    assert_eq!(workbook.store().get_cell(0, 2, 0).num(), 2.0);
    assert_eq!(workbook.read_formulas(1), all);
}

/// After a stop, the same bytes come again.
#[test]
fn two_openings_of_the_same_pieces_have_different_versions() {
    let versions = [1, 2].map(|random| advance_to_the_end(&mut with_pieces(random)).0.version);
    assert!(versions[0].is_some() && versions[0] != versions[1]);
}

#[test]
fn the_workbook_is_taken_once_and_only_when_it_is_open() {
    let mut opening = with_pieces(1);
    assert!(opening.take().is_none());
    opening.advance();
    assert!(opening.take().is_none());

    let (opened, _) = advance_to_the_end(&mut opening);
    assert!(opening.take().is_some());
    assert!(opening.take().is_none());
    assert_eq!(opening.advance(), opened);
}

#[test]
fn the_first_fault_is_told_and_stays() {
    let mut opening = OpeningWorkbook::of_pieces(CellStore::new(), HEAD, Opening::new(1));
    opening.add_cells("s1", "B7", &one_cell(1.0));
    opening.add_cells("s2", "A1", b"nothing that anybody can read");
    opening.add_objects("neither is this");

    let refused = opening.advance();
    assert_eq!(refused.status, OpenStatus::Refused);
    assert_eq!(refused.problems.len(), 1);
    assert!(refused.problems[0].message.contains("B7"), "{refused:?}");
    assert_eq!(opening.advance(), refused);
    assert!(opening.take().is_none());
    assert_eq!(
        format!("{opening:?}"),
        r#"OpeningWorkbook { state: "refused", .. }"#
    );
}

/// A mistake of the caller, which must not stop the engine.
#[test]
fn a_piece_that_comes_after_the_first_step_refuses_the_opening() {
    let mut storing = with_pieces(1);
    storing.advance();
    let mut opened = with_pieces(1);
    advance_to_the_end(&mut opened);
    let of_file = OpeningWorkbook::of_file(CellStore::new(), as_file(), Opening::new(1));

    for mut opening in [storing, opened, of_file] {
        opening.add_cells("s1", "A1", &one_cell(1.0));
        let refused = opening.advance();
        assert_eq!(refused.status, OpenStatus::Refused);
        assert!(refused.problems[0].message.contains("after the first step"));
        assert!(opening.take().is_none());
    }
}

#[test]
fn what_is_missing_or_unreadable_refuses_the_opening() {
    let refused = |mut opening: OpeningWorkbook| {
        let (answer, _) = advance_to_the_end(&mut opening);
        assert_eq!(answer.status, OpenStatus::Refused);
        answer.problems[0].message.clone()
    };
    let of = |head: &str| OpeningWorkbook::of_pieces(CellStore::new(), head, Opening::new(1));

    let mut without_objects = of(HEAD);
    without_objects.add_cells("s1", "A1", &one_cell(1.0));
    without_objects.add_cells("s1", "A2", &one_cell(1.0));
    assert!(refused(without_objects).contains("1 lists of objects, and 0 came"));

    let mut without_cells = of(HEAD);
    without_cells.add_objects(NOTES);
    assert!(refused(without_cells).contains("are missing"));

    assert!(refused(of("{")).contains("not JSON"));
    for (place, message) in [("A1:B2", "is no cell"), ("", "is no cell")] {
        let mut wrong_place = of(HEAD);
        wrong_place.add_cells("s1", place, &one_cell(1.0));
        assert!(refused(wrong_place).contains(message), "{place}");
    }

    let no_document = b"sku,quantity\n1,2".to_vec();
    let opening = OpeningWorkbook::of_file(CellStore::new(), no_document, Opening::new(1));
    assert!(refused(opening).contains("no Sheetwrite document"));
}
