//! What must hold for undo. Each test failed on 7bab72768. Goes to crates/engine/src/workbook/tests/must_hold.rs,
//! with `mod must_hold;` in workbook/tests.rs. The numbers are those of LineReaderUndo; "own" is mine.
use std::collections::BTreeSet;

use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    edits_from_json, from_json, Change, Direction, EditOptions, EditResult, EditStatus,
    ObjectChanges, OnRefusedCell, ProblemCode, SheetId, UndoOptions,
};

use super::{empty, make, protect, write, write_as_other, INSERT_ROW_1, SORT_DOWN};
use crate::sheet_handle::SheetHandle;
use crate::store::edits::made_changes::tests::Content;
use crate::store::CellStore;
use crate::workbook::Workbook;

const BOLD: &str = r#""style":{"font":{"bold":true}}"#;

fn undo(book: &mut Workbook) -> EditResult {
    book.undo(&UndoOptions::default())
}

fn undo_what_is_open(book: &mut Workbook) -> EditResult {
    book.undo(&UndoOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..UndoOptions::default()
    })
}

fn number(book: &Workbook, row: usize, column: usize) -> f64 {
    book.store().get_cell(0, row, column).num()
}

/// A sheet of 8 rows and 4 columns with a data source. Everything is loaded except `missing`.
fn with_data_source(missing: Option<(usize, usize)>) -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(4, 8, 0, 1 << 20, 30).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    for row in 0..8 {
        for column in 0..4 {
            if missing != Some((row, column)) {
                store.clear_cell(sheet, row, column, 0);
            }
        }
    }
    store.commit_sources();
    Workbook::new(store)
}

fn unsaved(book: &Workbook) -> BTreeSet<(u32, u32)> {
    book.store().unsaved_cells(SheetHandle::from_raw(0))
}

#[test]
fn point_1_a_cleared_formula_stays_away_from_a_cell_that_is_protected_since() {
    let mut book = empty();
    write(&mut book, "Data!A1", r#"[[{"formula":"=1+1"}]]"#);
    make(&mut book, r#"{"action":"clearCells","target":"Data!A1"}"#);
    protect(&mut book, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = undo(&mut book);

    assert_eq!(book.store().formula_source(0, 0, 0), None, "{undone:?}");
    assert_eq!(undone.status, EditStatus::Refused);
}

#[test]
fn point_2_somebody_elses_cell_survives_an_edit_that_was_completed_with_an_inserted_row() {
    let mut book = empty();
    let first = write(&mut book, "Data!A2", "[[1]]");
    write_as_other(&mut book, (1, 0), Content::Number(9.0));
    let options = EditOptions {
        completes: Some(first.local_revision),
        ..EditOptions::default()
    };
    let second = book.edit(
        edits_from_json(&format!("[{INSERT_ROW_1}]")).unwrap(),
        &options,
    );
    assert_eq!(second.status, EditStatus::Changed);
    assert_eq!(number(&book, 2, 0), 9.0, "their 9 moves down with its row");

    let undone = undo(&mut book);

    assert!(
        (0..4).any(|row| number(&book, row, 0) == 9.0),
        "their 9 is gone: {undone:?}"
    );
}

#[test]
fn point_3_somebody_elses_note_survives_the_undo_of_the_row_it_is_in() {
    let mut book = empty();
    make(&mut book, INSERT_ROW_1);
    let note =
        r#"[{"type":"note","sheetId":"s1","put":{"id":"n1","cell":"A1","text":"their note"}}]"#;
    let changes = from_json::<ObjectChanges>(note).unwrap();
    book.make_confirmed(vec![Change::Document(changes.into())])
        .unwrap();
    let has_note = |book: &Workbook| {
        let notes = book.store().sheet_objects(0, "note");
        notes.is_some_and(|notes| notes.contains("their note"))
    };
    assert!(has_note(&book), "the note is there before the undo");

    let undone = undo(&mut book);

    assert!(
        has_note(&book),
        "their note is gone, and the answer is {undone:?}"
    );
}

#[test]
fn point_4_a_cell_that_an_undo_leaves_out_stays_saved() {
    let mut book = with_data_source(None);
    write(&mut book, "Data!A1:A2", "[[1],[2]]");
    book.store.mark_range_clean(0, 0, 8, 0, 4);
    assert_eq!(unsaved(&book), BTreeSet::new());
    protect(&mut book, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = undo_what_is_open(&mut book);

    assert_eq!(undone.status, EditStatus::Changed);
    assert_eq!(
        unsaved(&book),
        BTreeSet::from([(1, 0)]),
        "only A2 was changed"
    );
}

#[test]
fn point_5_what_the_server_has_confirmed_is_saved() {
    let mut book = with_data_source(None);

    write_as_other(&mut book, (0, 1), Content::Number(9.0));

    assert_eq!(number(&book, 0, 1), 9.0);
    assert_eq!(unsaved(&book), BTreeSet::new());
}

#[test]
fn point_7_an_undo_can_be_tried_again_once_the_cells_of_a_lock_are_loaded() {
    let mut book = with_data_source(Some((0, 3)));
    write(&mut book, "Data!A1", "[[1]]");
    protect(
        &mut book,
        r#"{"id":"r1","areas":["A1"],"lockedWhen":"=$D1=1"}"#,
    );

    let undone = undo(&mut book);

    assert_eq!(undone.problems[0].code, ProblemCode::NotLoaded);
    assert!(
        book.can_undo(),
        "the step is gone, although the lock may be open"
    );
}

#[test]
fn point_8_only_rows_that_stay_closed_are_named() {
    let mut book = empty();
    protect(
        &mut book,
        r#"{"id":"r1","areas":["A1:B6"],"lockedWhen":"=$B1=\"Done\""}"#,
    );
    write(&mut book, "Data!A1:B2", r#"[[1,"Open"],[2,"Open"]]"#);
    write(&mut book, "Data!A1:B2", r#"[[5,"Done"],[6,"Done"]]"#);
    protect(&mut book, r#"{"id":"r2","areas":["A2:B2"]}"#);

    let undone = undo_what_is_open(&mut book);

    assert_eq!(
        (number(&book, 0, 0), number(&book, 1, 0)),
        (1.0, 6.0),
        "row 1 is undone, row 2 isn't"
    );
    let told: Vec<_> = undone
        .problems
        .iter()
        .map(|one| one.message.to_string())
        .collect();
    assert!(
        !told.iter().any(|message| message.contains("A1")),
        "row 1 was undone: {told:?}"
    );
}

#[test]
fn point_9_a_check_says_what_the_edit_does() {
    let mut book = empty();
    let first = write(&mut book, "Data!A1", "[[1]]");
    undo(&mut book);
    let late = r#"[{"action":"writeCells","target":"Data!B1","values":[[5]]}]"#;
    let options = EditOptions {
        completes: Some(first.local_revision),
        ..EditOptions::default()
    };

    let checked = book.check(edits_from_json(late).unwrap(), &options);
    let made = book.edit(edits_from_json(late).unwrap(), &options);

    assert_eq!(checked.status, made.status);
}

#[test]
fn point_10_a_cell_whose_style_did_not_change_does_not_close_the_undo() {
    let mut book = empty();
    make(
        &mut book,
        &format!(r#"{{"action":"setCellStyle","target":"Data!A1",{BOLD}}}"#),
    );
    make(
        &mut book,
        &format!(r#"{{"action":"setCellStyle","target":"Data!A1:A2",{BOLD}}}"#),
    );
    protect(&mut book, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = undo(&mut book);

    assert_eq!(
        undone.status,
        EditStatus::Changed,
        "only A2 became bold: {undone:?}"
    );
}

#[test]
fn point_11_the_row_order_of_a_sort_counts_in_the_memory_of_the_steps() {
    let bytes_of_sort = |rows: usize| {
        let mut book = empty();
        let values: Vec<_> = (1..=rows).map(|value| format!("[{value}]")).collect();
        write(
            &mut book,
            &format!("Data!A1:A{rows}"),
            &format!("[{}]", values.join(",")),
        );
        make(
            &mut book,
            &SORT_DOWN.replace("A1:B2", &format!("A1:B{rows}")),
        );
        book.steps.take(Direction::Undo).unwrap().byte_length()
    };

    assert!(
        bytes_of_sort(8) > bytes_of_sort(2),
        "8 rows: {}, 2 rows: {}",
        bytes_of_sort(8),
        bytes_of_sort(2)
    );
}

#[test]
fn point_14_a_redo_names_the_same_moved_cells_as_the_edit() {
    let mut book = empty();
    write(&mut book, "Data!A1:A6", "[[1],[2],[3],[4],[5],[6]]");
    let moved = |result: &EditResult| -> Vec<_> {
        result
            .moved_cells
            .iter()
            .map(|one| format!("{} to {}", one.source, one.target))
            .collect()
    };
    let made = make(
        &mut book,
        r#"{"action":"insertCells","target":"Data!A2","shift":"down"}"#,
    );
    undo(&mut book);

    let redone = book.redo(&UndoOptions::default());

    assert_eq!(moved(&redone), moved(&made));
}

#[test]
fn own_one_undo_never_takes_back_an_older_edit_without_a_word() {
    let mut book = empty();
    write(&mut book, "Data!A8", "[[1]]");
    write(&mut book, "Data!A1", "[[2]]");
    let row_1 = LineShift::Remove(Lines::new(Axis::Row, 0, 1).unwrap());
    let theirs = Change::Move(sheetwrite_document::MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(row_1),
    });
    book.make_confirmed(vec![theirs]).unwrap();
    assert_eq!(number(&book, 6, 0), 1.0, "my older 1 moves up to A7");

    let undone = undo(&mut book);

    assert_eq!(
        number(&book, 6, 0),
        1.0,
        "the older edit was taken back: {undone:?}"
    );
}
