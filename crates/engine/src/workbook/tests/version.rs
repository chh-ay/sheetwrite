//! What gives a workbook another version, and what doesn't.

use sheetwrite_document::Version;

use super::*;

/// With a data source of 8 rows, of which only the first 4 are loaded.
fn half_loaded() -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(4, 8, 4, 1 << 20, 100).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    load_rows(&mut store, 0..4);
    workbook_of(store)
}

fn load_rows(store: &mut CellStore, rows: std::ops::Range<usize>) {
    store.begin_page_load();
    for row in rows {
        for column in 0..4 {
            store.set_number(0, row, column, 1.0, 0);
        }
    }
    store.commit_sources();
}

fn edit(workbook: &mut Workbook, edit: &str, options: &EditOptions) -> EditResult {
    workbook.edit(edits_from_json(&format!("[{edit}]")).unwrap(), options)
}

fn expecting(version: Version) -> EditOptions {
    EditOptions {
        expected_version: Some(version),
        ..EditOptions::default()
    }
}

/// A question waits for its answer with the version from before.
#[test]
fn late_rows_and_a_calculation_leave_the_version() {
    let mut workbook = half_loaded();
    write(&mut workbook, "Data!A1", r#"{"formula":"=RAND()"}"#);
    let asked = workbook.version();

    load_rows(workbook.store_for_old_calls(), 4..8);
    workbook.store_for_old_calls().recompute_volatile(46_000.0);

    let clear = r#"{"action":"clearCells","target":"Data!A1"}"#;
    let result = edit(&mut workbook, clear, &expecting(asked));
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
    assert_eq!(result.version, asked.next());
}

#[test]
fn the_text_of_a_late_row_is_not_taken_for_a_blank_one() {
    let mut workbook = half_loaded();
    let sheet_id = SheetId::new("s1").unwrap();
    let texts = [0, 6].map(|row| {
        let cell = sheetwrite_base::CellPos {
            row: sheetwrite_base::Row::new(row).unwrap(),
            col: sheetwrite_base::Col::new(0).unwrap(),
        };
        workbook.input_text(&sheet_id, cell).unwrap()
    });
    assert_eq!(texts, [Some("1".to_owned()), None]);
}

#[test]
fn rows_that_are_not_loaded_can_hold_the_last_value() {
    let mut workbook = half_loaded();
    let sheet_id = SheetId::new("s1").unwrap();
    workbook.store_for_old_calls().clear_cell(0, 3, 3, 0);
    let last = workbook.last_filled_cell(&sheet_id).unwrap();
    assert_eq!((last.row.index(), last.col.index()), (7, 3));
}

#[test]
fn what_changes_nothing_leaves_the_version() {
    let mut workbook = empty();
    write(&mut workbook, "Data!A1", "[[1]]");
    protect(&mut workbook, r#"{"id":"r1","areas":["B1"]}"#);
    let before = workbook.version();
    let same = r#"{"action":"writeCells","target":"Data!A1","values":1}"#;
    let locked = r#"{"action":"writeCells","target":"Data!B1","values":1}"#;
    let usual = EditOptions::default();
    let skipping = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };

    let insert = edits_from_json(&format!("[{INSERT_ROW_1}]")).unwrap();
    let answers = [
        (workbook.check(insert, &usual), EditStatus::Changed),
        (edit(&mut workbook, same, &usual), EditStatus::Unchanged),
        (edit(&mut workbook, locked, &usual), EditStatus::Refused),
        (
            edit(&mut workbook, locked, &skipping),
            EditStatus::Unchanged,
        ),
        (
            workbook.redo(&UndoOptions::default()),
            EditStatus::Unchanged,
        ),
    ];

    for (result, status) in answers {
        assert_eq!((result.status, result.version), (status, before));
    }
    assert_eq!(workbook.version(), before);
}

#[test]
fn an_edit_an_undo_a_redo_and_somebody_elses_change_each_give_the_next_version() {
    let mut workbook = empty();
    let first = workbook.version();

    let made = write(&mut workbook, "Data!A1", "[[1]]");
    let undone = workbook.undo(&UndoOptions::default());
    let redone = workbook.redo(&UndoOptions::default());
    let answers = [made.version, undone.version, redone.version];
    assert_eq!(
        answers,
        [
            first.next(),
            first.next().next(),
            first.next().next().next()
        ]
    );

    write_as_other(&mut workbook, (3, 1), Content::Number(7.0));
    let result = edit(&mut workbook, INSERT_ROW_1, &expecting(redone.version));
    assert_eq!(codes(&result), [ProblemCode::WorkbookChanged]);
}
