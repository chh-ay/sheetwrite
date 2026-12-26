//! What an undo does when somebody else has changed or closed cells since.

use sheetwrite_document::{from_json, Direction, ObjectChanges, SheetProtection};

use super::*;
use crate::sheet_handle::SheetHandle;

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
    Workbook::new(store)
}

fn unsaved(workbook: &Workbook) -> usize {
    workbook.store.unsaved_cells(SheetHandle::from_raw(0)).len()
}

fn put_as_other(workbook: &mut Workbook, object_type: &str, json: &str) {
    let change = format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{json}}}]"#);
    let objects: ObjectChanges = from_json(&change).unwrap();
    let change = Change::Document(DocumentChanges::from(objects));
    workbook.make_confirmed(vec![change]).unwrap();
}

fn protect_sheet(workbook: &mut Workbook) {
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

#[test]
fn a_joined_edit_leaves_somebody_elses_value() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!A2", "[[1]]");
    write_as_other(&mut workbook, (1, 0), Content::Number(9.0));
    let options = EditOptions {
        completes: Some(first.local_revision),
        ..EditOptions::default()
    };
    let insert = edits_from_json(&format!("[{INSERT_ROW_1}]")).unwrap();
    assert_eq!(workbook.edit(insert, &options).status, EditStatus::Changed);

    workbook.undo(&UndoOptions::default());

    let holds_it = |row| workbook.store().get_cell(0, row, 0).num().to_bits() == 9.0_f64.to_bits();
    assert!((0..4).any(holds_it), "{:?}", shown(&workbook));
}

/// Taking the edit back would remove the cells A1:B1 or paste over them.
#[test]
fn an_undo_does_not_remove_somebody_elses_object() {
    for edit in [
        INSERT_ROW_1,
        r#"{"action":"insertCells","target":"Data!A1:B1","shift":"down"}"#,
        r#"{"action":"moveCells","source":"Data!A1:B1","startCell":"Data!D1"}"#,
    ] {
        for (object_type, json) in [
            ("note", r#"{"id":"n9","cell":"B1","text":"theirs"}"#),
            ("merge", r#"{"id":"m9","area":"A1:B1"}"#),
            (
                "link",
                r#"{"id":"l9","areas":["B1"],"target":{"web":"https://example.com"}}"#,
            ),
        ] {
            let mut workbook = empty();
            write(&mut workbook, "Data!A1:B1", "[[1,2]]");
            make(&mut workbook, edit);
            put_as_other(&mut workbook, object_type, json);
            let before = workbook.store().sheet_objects(0, object_type);

            let undone = workbook.undo(&UndoOptions::default());

            assert_eq!(
                codes(&undone),
                [ProblemCode::ChangedByOther],
                "{edit} {object_type}"
            );
            let after = workbook.store().sheet_objects(0, object_type);
            assert_eq!(after, before, "{edit}");
        }
    }
}

#[test]
fn a_cell_that_an_undo_skips_is_not_unsaved() {
    let mut workbook = paged();
    write(&mut workbook, "Data!A1:A2", "[[1],[2]]");
    workbook.store.mark_range_clean(0, 0, 7, 0, 3);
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
    workbook.store.begin_page_load();
    workbook.store.set_string(0, 0, 3, "Open", 0);
    workbook.store.commit_sources();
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
    assert_eq!(only.count, None, "{only:?}");
}

#[test]
fn a_check_says_what_the_edit_does() {
    let mut workbook = empty();
    let first = write(&mut workbook, "Data!A1", "[[1]]");
    workbook.undo(&UndoOptions::default());
    let options = EditOptions {
        completes: Some(first.local_revision),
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

/// What somebody did across the gap that my deletion left can't be about cells that weren't
/// there.
#[test]
fn deleted_cells_come_back_whatever_somebody_did_across_the_gap() {
    let no_step = EditOptions {
        permissions: from_json(r#"["r9"]"#).unwrap(),
        ..EditOptions::default()
    };
    let deletions: [(&str, &[usize]); 2] = [
        (
            r#"{"action":"deleteCells","target":"Data!3:3"}"#,
            &[8, 9, 10, 11],
        ),
        (
            r#"{"action":"deleteCells","target":"Data!B:B"}"#,
            &[1, 5, 9, 13, 17, 21, 25, 29],
        ),
    ];
    for (deletion, deleted) in deletions {
        for theirs in [
            r#"{"action":"writeCells","target":"Data!A1:C5","values":900}"#,
            r#"{"action":"clearCells","target":"Data!A1:C5"}"#,
            r#"{"action":"setCellStyle","target":"Data!A1:C5","style":{"font":{"bold":true}}}"#,
            r#"{"action":"sortRows","target":"Data!A1:C5","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
        ] {
            for is_with_step_between in [false, true] {
                let mut workbook = empty();
                let rows: Vec<_> = (0..8)
                    .map(|row| [1, 2, 3, 4].map(|column| row * 4 + column))
                    .collect();
                write(&mut workbook, "Data!A1:D8", &format!("{rows:?}"));
                let before = numbers(&workbook);
                make(&mut workbook, deletion);
                if is_with_step_between {
                    make(
                        &mut workbook,
                        r#"{"action":"deleteCells","target":"Data!5:5"}"#,
                    );
                }
                let edits = edits_from_json(&format!("[{theirs}]")).unwrap();
                assert_eq!(workbook.edit(edits, &no_step).status, EditStatus::Changed);

                if is_with_step_between {
                    workbook.undo(&UndoOptions::default());
                }
                let undone = workbook.undo(&UndoOptions::default());

                let context = format!("{deletion} {theirs} {is_with_step_between}");
                assert_eq!(undone.status, EditStatus::Changed, "{context}: {undone:?}");
                let after = numbers(&workbook);
                for &place in deleted {
                    assert_eq!(
                        after[place].to_bits(),
                        before[place].to_bits(),
                        "{context}: {after:?}"
                    );
                }
            }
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
        completes: Some(first.local_revision),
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
    assert_eq!(counts, [Some(2)], "{undone:?}");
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
        let other = workbook.store.add_sheet(4, 8);
        workbook.store.set_sheet_name(other, "s2", "Other");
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
