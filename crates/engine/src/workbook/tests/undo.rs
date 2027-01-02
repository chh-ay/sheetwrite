//! What an undo does when somebody else has changed or closed cells since.

use sheetwrite_document::{from_json, Direction, SheetProtection};

use super::*;
use crate::sheet_handle::SheetHandle;
use crate::{NameInput, NameTarget};

/// 4 columns and 8 rows with a data source, all loaded except column D.
fn paged() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(4, 8, 0, 1 << 20, 100).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    for row in 0..8 {
        for column in 0..3 {
            store.clear_cell(sheet, row, column, 0);
        }
    }
    store.commit_sources();
    Workbook::new(store, Opening::new(1))
}

fn unsaved(workbook: &Workbook) -> usize {
    workbook
        .store()
        .unsaved_cells(SheetHandle::from_raw(0))
        .len()
}

fn put_as_other(workbook: &mut Workbook, object_type: &str, json: &str) {
    put_on_sheet(workbook, "s1", object_type, json);
}

pub(super) fn put_on_sheet(workbook: &mut Workbook, sheet_id: &str, object_type: &str, json: &str) {
    let change = format!(r#"[{{"type":"{object_type}","sheetId":"{sheet_id}","put":{json}}}]"#);
    let objects: ObjectChanges = from_json(&change).unwrap();
    let change = Change::Document(DocumentChanges::from(objects));
    workbook.make_confirmed(vec![change]).unwrap();
}

pub(super) fn protect_sheet(workbook: &mut Workbook) {
    let protection: SheetProtection = from_json("{}").unwrap();
    let on_sheet = DocumentChanges {
        settings: vec![(
            SheetId::new("s1").unwrap(),
            SettingsChange::Protection(Some(Box::new(protection))),
        )],
        ..DocumentChanges::default()
    };
    workbook
        .make_confirmed(vec![Change::Document(on_sheet)])
        .unwrap();
}

/// Recorded in Excel with real keys.
#[test]
fn a_typed_line_break_wraps_the_cell_in_the_same_step() {
    let type_text =
        |text: &str| format!(r#"{{"action":"enterText","target":"Data!A1","text":"{text}"}}"#);
    let wraps = |workbook: &Workbook| {
        let store = workbook.store();
        let style = store.get_cell(0, 0, 0).style();
        store
            .styles_as_json(&[style])
            .contains(r#""wrapText":true"#)
    };
    let options = UndoOptions::default();
    let off =
        r#"{"action":"setCellStyle","target":"Data!A1","style":{"alignment":{"wrapText":false}}}"#;

    for before in ["[]", &format!("[{off}]")] {
        let mut workbook = empty();
        workbook.edit(edits_from_json(before).unwrap(), &EditOptions::default());
        make(&mut workbook, &type_text(r"one\ntwo"));
        assert!(wraps(&workbook));

        workbook.undo(&options);
        assert_eq!(shown(&workbook)[0], "");
        assert!(!wraps(&workbook));
        workbook.redo(&options);
        assert_eq!(shown(&workbook)[0], "one\ntwo");
        assert!(wraps(&workbook));

        let again = edits_from_json(&format!("[{}]", type_text(r"one\ntwo"))).unwrap();
        let repeated = workbook.edit(again, &EditOptions::default());
        assert_eq!(repeated.status, EditStatus::Unchanged);
        make(&mut workbook, &type_text("onetwo"));
        assert!(wraps(&workbook), "it stays when the break goes");
    }

    let mut workbook = empty();
    make(&mut workbook, &type_text(r"-1\n-2\n-3"));
    assert_eq!(formula_text(workbook.store(), 0, 0, 0), "=-1\n-2\n-3");
    assert!(!wraps(&workbook));
}

#[test]
fn a_cleared_formula_does_not_come_back_into_a_closed_cell() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", r#"{"formula":"=1+1"}"#);
    make(
        &mut workbook,
        r#"{"action":"clearCells","target":"Data!A1"}"#,
    );
    protect(&mut workbook, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused, "{undone:?}");
    assert_eq!(shown(&workbook), ["", "", "", ""]);
}

/// My edit had closed both rows itself. Row 2 is closed by somebody else's value now.
#[test]
fn a_cell_that_somebody_elses_value_closes_stays_as_it_is() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A2:C3", "[[1,2,0],[3,4,0]]");
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["A2:C3"],"lockedWhen":"=$C2>5"}"#,
    );
    write(&mut workbook, "Data!A2:C3", "[[5,6,7],[5,6,7]]");
    write_as_other(&mut workbook, (1, 2), Content::Number(9.0));

    let refused = workbook.undo(&UndoOptions::default());
    assert_eq!(refused.status, EditStatus::Refused, "{refused:?}");

    let undone = workbook.undo(&UndoOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..UndoOptions::default()
    });
    assert!(codes(&undone).contains(&ProblemCode::Locked), "{undone:?}");
    let rows = [1, 2].map(|row| {
        [0, 1, 2].map(|column| workbook.store().get_cell(0, row, column).num().to_bits())
    });
    assert_eq!(
        rows,
        [[5.0, 6.0, 9.0], [3.0, 4.0, 0.0]].map(|row| row.map(f64::to_bits))
    );
}

#[test]
fn a_joined_edit_leaves_somebody_elses_value() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!A2", "[[1]]");
    write_as_other(&mut workbook, (1, 0), Content::Number(9.0));
    let options = EditOptions {
        completes: Some(first.version),
        ..EditOptions::default()
    };
    let insert = edits_from_json(&format!("[{INSERT_ROW_1}]")).unwrap();
    assert_eq!(workbook.edit(insert, &options).status, EditStatus::Changed);

    workbook.undo(&UndoOptions::default());

    let holds_it = |row| workbook.store().get_cell(0, row, 0).num().to_bits() == 9.0_f64.to_bits();
    assert!((0..4).any(holds_it), "{:?}", shown(&workbook));
}

/// "Data" and "Other", with numbers in A1:B3 and D5:E7 of "Data".
fn two_sheets() -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(6, 12);
        store.set_sheet_name(sheet, id, name);
    }
    let mut workbook = Workbook::new(store, Opening::new(1));
    write(&mut workbook, "Data!A1:B3", "[[1,2],[3,4],[5,6]]");
    write(&mut workbook, "Data!D5:E7", "[[1,2],[3,4],[5,6]]");
    workbook
}

fn objects(workbook: &Workbook, object_type: &str) -> [Option<String>; 2] {
    [0, 1].map(|sheet| workbook.store().sheet_objects(sheet, object_type))
}

/// Taking the edit back would remove the cells A1:B3 of the sheet, paste over them or move
/// them.
#[test]
fn an_undo_neither_removes_nor_moves_somebody_elses_object() {
    for (edit, sheet_id) in [
        (r#"{"action":"insertCells","target":"Data!1:3"}"#, "s1"),
        (r#"{"action":"insertCells","target":"Data!A:B"}"#, "s1"),
        (
            r#"{"action":"insertCells","target":"Data!A1:B3","shift":"down"}"#,
            "s1",
        ),
        (
            r#"{"action":"insertCells","target":"Data!A1:B3","shift":"right"}"#,
            "s1",
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:B3","startCell":"Data!D5"}"#,
            "s1",
        ),
        (
            r#"{"action":"moveCells","source":"Data!D5:E7","startCell":"Data!A1"}"#,
            "s1",
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:B3","startCell":"Other!A1"}"#,
            "s1",
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:B3","startCell":"Other!A1"}"#,
            "s2",
        ),
    ] {
        for (object_type, json) in [
            ("note", r#"{"id":"o9","cell":"B2","text":"theirs"}"#),
            (
                "link",
                r#"{"id":"o9","areas":["B2"],"target":{"web":"https://example.com"}}"#,
            ),
            ("merge", r#"{"id":"o9","area":"A2:B2"}"#),
            (
                "validationRule",
                r#"{"id":"o9","areas":["A1:B3"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=9"}}}}"#,
            ),
            (
                "conditionalFormat",
                r#"{"id":"o9","areas":["A1:B3"],"priority":1,"condition":{"formula":"=A1>3"}}"#,
            ),
            (
                "table",
                r#"{"id":"o9","name":"Theirs","area":"A1:B3","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#,
            ),
        ] {
            let mut workbook = two_sheets();
            make(&mut workbook, edit);
            put_on_sheet(&mut workbook, sheet_id, object_type, json);
            let before = objects(&workbook, object_type);

            let undone = workbook.undo(&UndoOptions::default());

            let context = format!("{edit} {object_type}");
            assert_eq!(codes(&undone), [ProblemCode::ChangedByOther], "{context}");
            assert_eq!(objects(&workbook, object_type), before, "{context}");
        }
    }
}

/// Only a piece of the rule would go with the cells. Whole rows leave it as it is.
#[test]
fn an_undo_does_not_tear_a_piece_out_of_somebody_elses_rule() {
    const RULE: &str =
        r#"{"id":"o9","areas":["A1:B12"],"priority":1,"condition":{"formula":"=$A1>3"}}"#;
    for (edit, codes_of_undo) in [
        (
            r#"{"action":"moveCells","source":"Data!D5:E7","startCell":"Data!A1"}"#,
            &[ProblemCode::ChangedByOther][..],
        ),
        (
            r#"{"action":"insertCells","target":"Data!A1:A3","shift":"right"}"#,
            &[ProblemCode::ChangedByOther],
        ),
        (r#"{"action":"insertCells","target":"Data!1:3"}"#, &[]),
    ] {
        let mut workbook = two_sheets();
        make(&mut workbook, edit);
        put_as_other(&mut workbook, "conditionalFormat", RULE);

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(codes(&undone), codes_of_undo, "{edit}");
    }
}

#[test]
fn the_undo_of_a_sort_takes_somebody_elses_note_along_with_its_row() {
    let mut workbook = two_sheets();
    make(&mut workbook, &SORT_DOWN.replace("A1:B2", "A1:B3"));
    put_as_other(
        &mut workbook,
        "note",
        r#"{"id":"n9","cell":"B1","text":"theirs"}"#,
    );

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    let [notes, _] = objects(&workbook, "note");
    assert!(
        notes.as_ref().is_some_and(|own| own.contains("B3")),
        "{notes:?}"
    );
}

#[test]
fn a_cell_that_an_undo_skips_is_not_unsaved() {
    let mut workbook = paged();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    workbook
        .store_for_old_calls()
        .mark_range_clean(0, 0, 7, 0, 3);
    assert_eq!(unsaved(&workbook), 0, "the test is set up");
    protect(&mut workbook, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = workbook.undo(&skipping());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(unsaved(&workbook), 1);
}

#[test]
fn what_the_server_confirmed_is_saved() {
    let mut workbook = paged();
    write_as_other(&mut workbook, (0, 0), Content::Number(9.0));
    assert_eq!(unsaved(&workbook), 0);
}

#[test]
fn an_undo_waits_for_the_cell_that_its_lock_reads() {
    let mut workbook = paged();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    protect(
        &mut workbook,
        r#"{"id":"r1","areas":["A1:B1"],"lockedWhen":"=$D1=\"Done\""}"#,
    );

    // A2 isn't protected, but it waits with A1.
    for options in [UndoOptions::default(), skipping()] {
        let waiting = workbook.undo(&options);
        assert_eq!(codes(&waiting), [ProblemCode::NotLoaded]);
        assert!(workbook.can_undo());
        assert_eq!(shown(&workbook), ["1", "", "2", ""]);
    }
    workbook.store_for_old_calls().begin_page_load();
    workbook
        .store_for_old_calls()
        .set_string(0, 0, 3, "Open", 0);
    workbook.store_for_old_calls().commit_sources();
    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
}

/// The undo opens row 1. Row 2 is closed for good.
#[test]
fn only_the_cells_that_stay_are_named() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:B2", r#"[[1,"Open"],[2,"Open"]]"#);
    write(&mut workbook, "Data!A1:B2", r#"[[5,"Done"],[6,"Open"]]"#);
    write_as_other(&mut workbook, (1, 1), Content::Text("Done"));

    let undone = workbook.undo(&skipping());

    assert_eq!(shown(&workbook), ["1", "Open", "6", "Done"]);
    let locked: Vec<_> = undone
        .problems
        .iter()
        .filter(|problem| problem.code == ProblemCode::Locked)
        .collect();
    let [only] = locked.as_slice() else {
        panic!("one reason for one cell: {locked:?}");
    };
    assert!(only.message.starts_with("Data!A2 is locked"), "{only:?}");
    assert_eq!(only.count, 1, "{only:?}");
}

#[test]
fn a_check_says_what_the_edit_does() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!A1", "[[1]]");
    workbook.undo(&UndoOptions::default());
    let options = EditOptions {
        completes: Some(first.version),
        ..EditOptions::default()
    };
    let edits = || {
        let edit = r#"[{"action":"writeCells","target":"Data!B1","values":[[5]]}]"#;
        edits_from_json(edit).unwrap()
    };

    let checked = workbook.check(edits(), &options).status;
    assert_eq!(checked, workbook.edit(edits(), &options).status);
}

#[test]
fn a_style_that_was_there_already_asks_nothing() {
    let mut workbook = empty();
    let bold = |target: &str| {
        format!(
            r#"{{"action":"setCellStyle","target":"{target}","style":{{"font":{{"bold":true}}}}}}"#
        )
    };
    make(&mut workbook, &bold("Data!A1"));
    make(&mut workbook, &bold("Data!A1:A2"));
    protect(&mut workbook, r#"{"id":"r1","areas":["A1"]}"#);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
}

#[test]
fn a_redo_names_the_same_moved_cells_as_its_edit() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A2:A3", "[[1],[2]]");
    let push = r#"{"action":"insertCells","target":"Data!A2","shift":"down"}"#;
    let made = make(&mut workbook, push);
    workbook.undo(&UndoOptions::default());

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.moved_cells, made.moved_cells);
}

/// The 5 stands for itself, although its row is new. The row lies inside the range: one above
/// it would only push the range down.
#[test]
fn a_redo_asks_the_locks_for_a_value_in_an_inserted_row() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    let edits = r#"[{"action":"insertCells","target":"Data!2:2"},
        {"action":"writeCells","target":"Data!A2","values":[[5]]}]"#;
    let made = workbook.edit(edits_from_json(edits).unwrap(), &EditOptions::default());
    assert_eq!(made.status, EditStatus::Changed, "{made:?}");
    workbook.undo(&UndoOptions::default());
    protect(&mut workbook, r#"{"id":"r1","areas":["A1:A8"]}"#);
    let as_new = workbook.check(edits_from_json(edits).unwrap(), &EditOptions::default());
    assert_eq!(as_new.status, EditStatus::Refused, "the test is set up");

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(codes(&redone), [ProblemCode::Protected]);
    assert_eq!(shown(&workbook), ["1", "", "2", ""]);
}

fn change_row_as_other(workbook: &mut Workbook, row: u32, edit: fn(Lines) -> LineShift) {
    let lines = Lines::new(Axis::Row, row, 1).unwrap();
    let shift = Change::Move(MoveChange::Shift {
        sheet: SheetId::new("s1").unwrap(),
        shift: Shift::Lines(edit(lines)),
    });
    workbook.make_confirmed(vec![shift]).unwrap();
}

fn remove_row_as_other(workbook: &mut Workbook, row: u32) {
    change_row_as_other(workbook, row, LineShift::Remove);
}

const NOTE_IN_ROW_2: &str = r#"{"id":"n9","cell":"B2","text":"theirs"}"#;

/// I write into A2 and insert a row above, so the first step stands beneath a move.
fn with_a_step_beneath_a_move() -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!A2", "[[1]]");
    make(&mut workbook, INSERT_ROW_1);
    workbook
}

#[test]
fn a_step_beneath_a_move_finds_what_somebody_else_did_later() {
    let options = UndoOptions::default();

    let mut workbook = with_a_step_beneath_a_move();
    write_as_other(&mut workbook, (2, 0), Content::Number(9.0));
    workbook.undo(&options);
    let theirs = workbook.undo(&options);
    assert_eq!(codes(&theirs), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["", "", "9", ""]);

    let mut workbook = with_a_step_beneath_a_move();
    remove_row_as_other(&mut workbook, 1);
    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["1", "", "", ""]);
    workbook.undo(&options);
    assert_eq!(shown(&workbook), ["", "", "", ""]);

    let mut workbook = empty();
    make(&mut workbook, INSERT_ROW_1);
    make(&mut workbook, INSERT_ROW_1);
    put_as_other(&mut workbook, "note", NOTE_IN_ROW_2);
    assert_eq!(workbook.undo(&options).status, EditStatus::Changed);
    let theirs = workbook.undo(&options);
    assert_eq!(codes(&theirs), [ProblemCode::ChangedByOther]);
}

#[test]
fn somebody_elses_note_holds_my_row_after_it_has_moved() {
    let mut workbook = empty();
    make(&mut workbook, INSERT_ROW_1);
    put_as_other(
        &mut workbook,
        "note",
        r#"{"id":"n9","cell":"B1","text":"theirs"}"#,
    );
    change_row_as_other(&mut workbook, 0, LineShift::Insert);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
}

#[test]
fn a_joined_edit_is_taken_back_first() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!A1", "[[1]]");
    complete(&mut workbook, &first, "A1");

    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "", ""]);
}

#[test]
fn a_value_that_somebody_else_wrote_over_mine_stays_when_the_edit_moved_it() {
    let mut workbook = empty();
    let write_and_insert =
        format!(r#"{{"action":"writeCells","target":"Data!A2","values":[[1]]}},{INSERT_ROW_1}"#);
    make(&mut workbook, &write_and_insert);
    write_as_other(&mut workbook, (2, 0), Content::Number(9.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["", "", "9", ""]);
}

#[test]
fn a_cut_stays_when_somebody_else_wrote_into_its_cells() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "[[1]]");
    make(
        &mut workbook,
        r#"{"action":"moveCells","source":"Data!A1","startCell":"Data!B1"}"#,
    );
    write_as_other(&mut workbook, (0, 1), Content::Number(9.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(codes(&undone), [ProblemCode::ChangedByOther]);
    assert_eq!(shown(&workbook), ["", "9", "", ""]);
}

/// The whole sheet by rows. Each cell starts with a number of its own.
fn numbers(workbook: &Workbook) -> Vec<f64> {
    let places = (0..8).flat_map(|row| (0..4).map(move |column| (row, column)));
    places
        .map(|(row, column)| workbook.store().get_cell(0, row, column).num())
        .collect()
}

/// I make my edits, somebody else makes one, and I undo all of mine. Returns the sheet before
/// and after.
fn after_my_undos(mine: &[&str], theirs: &str) -> [Vec<f64>; 2] {
    let no_step = EditOptions {
        permissions: from_json(r#"["r9"]"#).unwrap(),
        ..EditOptions::default()
    };
    let mut workbook = empty();
    let rows: Vec<_> = (0..8)
        .map(|row| [1, 2, 3, 4].map(|column| row * 4 + column))
        .collect();
    write(&mut workbook, "Data!A1:D8", &format!("{rows:?}"));
    let before = numbers(&workbook);

    for edit in mine {
        make(&mut workbook, edit);
    }
    let edits = edits_from_json(&format!("[{theirs}]")).unwrap();
    assert_eq!(workbook.edit(edits, &no_step).status, EditStatus::Changed);
    for edit in mine {
        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed, "{edit}: {undone:?}");
    }

    [before, numbers(&workbook)]
}

#[test]
fn a_deleted_line_comes_back_after_typing_into_the_last_cell() {
    for (line, (row, column), last) in [
        ("C:C", (0, 2), "Data!XFD1"),
        ("3:3", (2, 0), "Data!A1048576"),
    ] {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:C3", "[[1,2,7],[4,5,6],[7,8,9]]");
        let delete = format!(r#"{{"action":"deleteCells","target":"Data!{line}"}}"#);
        make(&mut workbook, &delete);
        write(&mut workbook, last, "[[5]]");

        for _ in 0..2 {
            workbook.undo(&UndoOptions::default());
            let undone = workbook.undo(&UndoOptions::default());
            assert_eq!(undone.status, EditStatus::Changed, "{line} {undone:?}");
            let back = workbook.store().get_cell(0, row, column).num();
            assert_eq!(back.to_bits(), 7_f64.to_bits(), "{line}");

            workbook.redo(&UndoOptions::default());
            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(redone.status, EditStatus::Changed, "{line} {redone:?}");
        }
    }
}

/// What somebody did across the gap that my deletion left can't be about cells that weren't
/// there.
#[test]
fn deleted_cells_come_back_whatever_somebody_did_across_the_gap() {
    const ROW_3: &str = r#"{"action":"deleteCells","target":"Data!3:3"}"#;
    const COLUMN_B: &str = r#"{"action":"deleteCells","target":"Data!B:B"}"#;
    const ROW_5: &str = r#"{"action":"deleteCells","target":"Data!5:5"}"#;
    const SORT: &str = r#"{"action":"sortRows","target":"Data!A1:C5","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;
    let in_row_3: fn(usize) -> bool = |place| place / 4 == 2;
    let in_column_b: fn(usize) -> bool = |place| place % 4 == 1;

    for theirs in [
        r#"{"action":"writeCells","target":"Data!A1:C5","values":900}"#,
        r#"{"action":"clearCells","target":"Data!A1:C5"}"#,
        r#"{"action":"setCellStyle","target":"Data!A1:C5","style":{"font":{"bold":true}}}"#,
        SORT,
    ] {
        for (mine, was_deleted) in [
            (&[ROW_3][..], in_row_3),
            (&[ROW_3, ROW_5], in_row_3),
            (&[COLUMN_B], in_column_b),
            (&[COLUMN_B, ROW_5], in_column_b),
        ] {
            // A column goes with the sorted rows: `sorted_rows.rs`.
            if theirs == SORT && mine.contains(&COLUMN_B) {
                continue;
            }
            let [before, after] = after_my_undos(mine, theirs).map(|sheet| -> Vec<_> {
                let deleted = (0..32).filter(|&place| was_deleted(place));
                deleted.map(|place| sheet[place].to_bits()).collect()
            });
            assert_eq!(after, before, "{mine:?} {theirs}");
        }
    }
}

#[test]
fn somebody_elses_merge_grows_over_the_row_that_comes_back() {
    let mut workbook = empty();
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    );
    put_as_other(&mut workbook, "merge", r#"{"id":"m9","area":"B2:C4"}"#);

    workbook.undo(&UndoOptions::default());

    let merges = workbook.store().sheet_objects(0, "merge").unwrap();
    assert!(merges.contains("B2:C5"), "{merges}");
}

/// I never wrote the formula's new text, so nobody has to hear that it stays away.
#[test]
fn a_formula_that_followed_my_rows_is_not_named() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", r#"{"formula":"=A3"}"#);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    );
    write_as_other(&mut workbook, (0, 0), Content::Number(9.0));

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(codes(&undone), []);
    assert_eq!(shown(&workbook), ["9", "", "", ""]);
}

#[test]
fn a_row_that_my_edit_closed_opens_again_after_it_has_moved() {
    let mut workbook = empty();
    protect(&mut workbook, ROWS_THAT_ARE_DONE);
    write(&mut workbook, "Data!A1:B1", r#"[[1,"Done"]]"#);
    change_row_as_other(&mut workbook, 0, LineShift::Insert);
    assert_eq!(shown(&workbook), ["", "", "1", "Done"]);

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(shown(&workbook), ["", "", "", ""]);
}

/// The second edit deletes the very row that holds their value. The undo brings it back.
#[test]
fn their_value_comes_back_with_the_row_that_i_deleted() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!A2", "[[1]]");
    write_as_other(&mut workbook, (1, 0), Content::Number(9.0));
    let options = EditOptions {
        completes: Some(first.version),
        ..EditOptions::default()
    };
    let delete = edits_from_json(r#"[{"action":"deleteCells","target":"Data!2:2"}]"#).unwrap();
    assert_eq!(workbook.edit(delete, &options).status, EditStatus::Changed);

    workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "9", ""]);
}

/// A step that somebody emptied stays, so that undoing it doesn't undo the one before it.
#[test]
fn one_undo_never_takes_back_the_edit_before_the_last_one() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A3", "[[8]]");
    write(&mut workbook, "Data!A1", "[[1]]");
    remove_row_as_other(&mut workbook, 0);
    assert_eq!(shown(&workbook), ["", "", "8", ""]);

    let nothing_left = workbook.undo(&UndoOptions::default());

    assert_eq!(shown(&workbook), ["", "", "8", ""]);
    assert_eq!(nothing_left.status, EditStatus::Unchanged);
    assert_eq!(codes(&nothing_left), [ProblemCode::ChangedByOther]);
    workbook.undo(&UndoOptions::default());
    assert_eq!(shown(&workbook), ["", "", "", ""]);
}

#[test]
fn each_place_is_named_once() {
    let mut workbook = empty();
    let edits = r#"[{"action":"writeCells","target":"Data!A1:B2","values":[[1,2],[3,4]]},
        {"action":"setCellStyle","target":"Data!A1:B2","style":{"font":{"bold":true}}}]"#;
    let made = workbook.edit(edits_from_json(edits).unwrap(), &EditOptions::default());
    assert_eq!(made.status, EditStatus::Changed, "{made:?}");
    write_as_other(&mut workbook, (0, 0), Content::Number(9.0));
    write_as_other(&mut workbook, (1, 1), Content::Number(9.0));

    let undone = workbook.undo(&UndoOptions::default());

    let counts: Vec<_> = undone.problems.iter().map(|one| one.count).collect();
    assert_eq!(counts, [2], "{undone:?}");
    let mut places: Vec<_> = undone
        .written_cells
        .iter()
        .map(|at| format!("{at:?}"))
        .collect();
    let count = places.len();
    places.sort();
    places.dedup();
    assert_eq!(places.len(), count, "{undone:?}");
}

/// Nobody changed anything since, so nothing may stop the undo. Clearing the format locks the
/// cells, and the sheet doesn't allow formats.
#[test]
fn an_edit_that_a_protected_sheet_allowed_can_be_undone() {
    for edit in [
        r#"{"action":"moveCells","source":"Data!B2","startCell":"Data!B3"}"#,
        r#"{"action":"moveCells","source":"Data!B2","startCell":"Other!A1"}"#,
        r#"{"action":"clearCells","target":"Data!B1:B2","parts":["styles"]}"#,
    ] {
        let mut workbook = empty();
        let other = workbook.store_for_old_calls().add_sheet(4, 8);
        workbook
            .store_for_old_calls()
            .set_sheet_name(other, "s2", "Other");
        write(&mut workbook, "Data!B1:B3", "[[1],[2],[3]]");
        make(
            &mut workbook,
            r#"{"action":"setCellStyle","target":"Data!B1:B3","style":{"protection":{"locked":false}}}"#,
        );
        protect_sheet(&mut workbook);
        make(&mut workbook, edit);

        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed, "{edit}: {undone:?}");
        assert!(undone.problems.is_empty(), "{edit}: {undone:?}");

        let redone = workbook.redo(&UndoOptions::default());
        assert_eq!(redone.status, EditStatus::Changed, "{edit}: {redone:?}");
        assert!(redone.problems.is_empty(), "{edit}: {redone:?}");
    }
}

#[test]
fn the_row_order_of_a_sort_counts_in_the_memory_of_the_steps() {
    let bytes_of_sort = |rows: usize| {
        let mut workbook = empty();
        let values: Vec<_> = (1..=rows).map(|value| format!("[{value}]")).collect();
        let target = format!("Data!A1:A{rows}");
        write(&mut workbook, &target, &format!("[{}]", values.join(",")));
        let sort = SORT_DOWN.replace("A1:B2", &format!("A1:B{rows}"));
        make(&mut workbook, &sort);
        let step = workbook.steps.take(Direction::Undo).unwrap();
        step.byte_length()
    };

    assert!(bytes_of_sort(8) > bytes_of_sort(2));
}

/// `Total` is B2:B6, and `Sum` adds the same cells up. A1 shows how many rows `Total` has and
/// where it begins, and C1 shows the sum. B8 reads `Total` from below: a name that stays too
/// large makes it circular.
fn with_names() -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!B2:B6", "[[1],[1],[1],[1],[1]]");
    let names = [
        ("Total", "=Data!$B$2:$B$6"),
        ("Sum", "=SUM(Data!$B$2:$B$6)+0"),
    ];
    let inputs = names.map(|(name, formula)| NameInput {
        name,
        scope: -1,
        target: NameTarget::Formula(formula),
    });
    assert!(workbook.store.bound().set_names(&inputs).is_empty());
    let range = NameInput {
        name: "Total",
        scope: -1,
        target: NameTarget::Range {
            sheet: 0,
            corners: [1, 1, 5, 1],
        },
    };
    assert!(workbook.store.bound().set_names(&[range]).is_empty());
    let size_and_place = r#"{"formula":"=ROWS(Total)*10+MIN(ROW(Total))"}"#;
    write(&mut workbook, "Data!A1", size_and_place);
    write(&mut workbook, "Data!C1", r#"{"formula":"=Sum"}"#);
    write(
        &mut workbook,
        "Data!B8",
        r#"{"formula":"=INDEX(Total,1,1)"}"#,
    );
    workbook
}

fn names_seen_from(workbook: &Workbook, first_row: usize) -> [f64; 3] {
    [(first_row, 0), (first_row, 2), (first_row + 7, 1)]
        .map(|(row, column)| workbook.store().get_cell(0, row, column).num())
}

#[test]
fn a_name_gets_its_cells_back() {
    let options = UndoOptions::default();
    let edits = [
        r#"{"action":"deleteCells","target":"Data!3:4"}"#,
        r#"{"action":"deleteCells","target":"Data!5:7"}"#,
        r#"{"action":"deleteCells","target":"Data!2:6"}"#,
        r#"{"action":"deleteCells","target":"Data!B:B"}"#,
        r#"{"action":"deleteCells","target":"Data!B2:B6","shift":"up"}"#,
        r#"{"action":"moveCells","source":"Data!D2:D6","startCell":"Data!B2"}"#,
        r#"{"action":"moveCells","source":"Data!6:6","startCell":"Data!A10","destinationMode":"insert"}"#,
        r#"{"action":"moveCells","source":"Data!2:2","startCell":"Data!A10","destinationMode":"insert"}"#,
        r#"{"action":"moveCells","source":"Data!4:4","startCell":"Data!A10","destinationMode":"insert"}"#,
        r#"{"action":"moveCells","source":"Data!9:9","startCell":"Data!A4","destinationMode":"insert"}"#,
    ];
    for edit in edits {
        let mut workbook = with_names();
        assert_eq!(names_seen_from(&workbook, 0), [52.0, 5.0, 1.0]);
        make(&mut workbook, edit);
        let cut = shown(&workbook);

        workbook.undo(&options);
        assert_eq!(names_seen_from(&workbook, 0), [52.0, 5.0, 1.0], "{edit}");
        workbook.redo(&options);
        assert_eq!(shown(&workbook), cut, "{edit}");

        // The rest of the way back goes past somebody else's row.
        change_row_as_other(&mut workbook, 0, LineShift::Insert);
        workbook.undo(&options);
        assert_eq!(names_seen_from(&workbook, 1), [53.0, 5.0, 1.0], "{edit}");
    }
}
