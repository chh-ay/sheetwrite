//! Rows that an app locks by a status, which people can neither see nor change.

use sheetwrite_document::{from_json, KeptText, Permissions};

use super::undo::put_on_sheet;
use super::*;

const ROWS: &str = r#"{"id":"rows","areas":["A1:G5"],"lockedWhen":"=$H1=\"Done\""}"#;

/// "kept 1" to "kept 5" in A1:A5. The app has put a state for each row into column H, which
/// is hidden and closed, and has given this person no permission.
fn with_locked_rows(locked: &[usize]) -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(9, 5);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = Workbook::new(store, Opening::new(1));
    let kept = [1, 2, 3, 4, 5].map(|row| format!(r#"["kept {row}"]"#));
    write(
        &mut workbook,
        "Data!A1:A5",
        &format!("[{}]", kept.join(",")),
    );

    let hidden = r#"[{"firstIndex":7,"lastIndex":7,"settings":{"isHidden":true}}]"#;
    let columns = SettingsChange::Columns(from_json(hidden).unwrap());
    let on_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), columns)],
        ..DocumentChanges::default()
    };
    workbook
        .make_confirmed(vec![Change::Document(on_sheet)])
        .unwrap();
    let status = r#"{"id":"status","areas":["H1:H5"],"permission":"app"}"#;
    put_on_sheet(&mut workbook, "s1", "protectedRange", status);
    put_on_sheet(&mut workbook, "s1", "protectedRange", ROWS);

    let states = [1, 2, 3, 4, 5].map(|row| {
        let state = if locked.contains(&row) {
            "Done"
        } else {
            "Open"
        };
        format!(r#"["{state}"]"#)
    });
    set_status(&mut workbook, "H1:H5", &format!("[{}]", states.join(",")));
    workbook
}

fn set_status(workbook: &mut Workbook, cells: &str, states: &str) {
    let edit = format!(r#"{{"action":"writeCells","target":"Data!{cells}","values":{states}}}"#);
    as_the_app(workbook, &edit);
}

/// The app gives its permission along with this one edit.
fn as_the_app(workbook: &mut Workbook, edit: &str) {
    let options = EditOptions {
        permissions: Permissions::new(vec![KeptText::new("app").unwrap()]).unwrap(),
        ..EditOptions::default()
    };
    let edits = edits_from_json(&format!("[{edit}]")).unwrap();
    let result = workbook.edit(edits, &options);
    assert_eq!(result.status, EditStatus::Changed, "{result:?}");
}

fn all_or_nothing(workbook: &mut Workbook, edit: &str) -> EditResult {
    let edits = edits_from_json(&format!("[{edit}]")).unwrap();
    workbook.edit(edits, &EditOptions::default())
}

/// Writes the cells that may be changed and names the others.
fn in_part(workbook: &mut Workbook, edits: &str) -> EditResult {
    let options = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    workbook.edit(edits_from_json(&format!("[{edits}]")).unwrap(), &options)
}

fn column(workbook: &Workbook, column: usize) -> [String; 5] {
    [0, 1, 2, 3, 4].map(|row| {
        let cell = workbook.store().get_cell(0, row, column);
        cell.string().unwrap_or_else(|| cell.num().to_string())
    })
}

/// Each range that refused cells, with the cells.
fn refused(result: &EditResult) -> Vec<(String, Vec<String>)> {
    let problems = result.problems.iter();
    let named = problems.filter_map(|problem| {
        let range = problem.object.as_ref()?.id.as_str().to_owned();
        let places = problem.places.as_ref().map_or_else(
            || problem.location.iter().map(ToString::to_string).collect(),
            |places| places.as_slice().iter().map(ToString::to_string).collect(),
        );
        Some((range, places))
    });
    named.collect()
}

fn paste(values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"Data!A1:A5","values":{values}}}"#)
}

const LETTERS: &str = r#"[["a"],["b"],["c"],["d"],["e"]]"#;

/// The edits, the locked rows, what column A holds afterwards, and the cells that are named.
type Case = (
    &'static str,
    String,
    &'static [usize],
    [&'static str; 5],
    &'static [&'static str],
);

#[test]
fn the_open_rows_are_written_and_the_locked_ones_are_named() {
    let formulas =
        r#"[[{"formula":"=1+1"}],["b"],[{"formula":"=2+2"}],["d"],[{"formula":"=3+3"}]]"#;
    let scattered = ["A1", "A3", "A5"].map(|cell| {
        format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":"{cell}"}}"#)
    });
    let clear = r#"{"action":"clearCells","target":"Data!A1:A5"}"#;
    let cases: [Case; 7] = [
        (
            "middle row",
            paste(LETTERS),
            &[3],
            ["a", "b", "kept 3", "d", "e"],
            &["Data!A3"],
        ),
        (
            "first row",
            paste(LETTERS),
            &[1],
            ["kept 1", "b", "c", "d", "e"],
            &["Data!A1"],
        ),
        (
            "last row",
            paste(LETTERS),
            &[5],
            ["a", "b", "c", "d", "kept 5"],
            &["Data!A5"],
        ),
        (
            "alternate rows",
            paste(LETTERS),
            &[2, 4],
            ["a", "kept 2", "c", "kept 4", "e"],
            &["Data!A2", "Data!A4"],
        ),
        (
            "formulas",
            paste(formulas),
            &[3],
            ["2", "b", "kept 3", "d", "6"],
            &["Data!A3"],
        ),
        (
            "a scattered write",
            scattered.join(","),
            &[3, 4],
            ["A1", "kept 2", "kept 3", "kept 4", "A5"],
            &["Data!A3"],
        ),
        (
            "a clear",
            clear.to_owned(),
            &[1, 2],
            ["kept 1", "kept 2", "0", "0", "0"],
            &["Data!A1:A2"],
        ),
    ];

    for (name, edits, locked, left, named) in cases {
        let mut workbook = with_locked_rows(locked);
        let result = in_part(&mut workbook, &edits);

        assert_eq!(result.status, EditStatus::Changed, "{name}: {result:?}");
        assert_eq!(column(&workbook, 0), left, "{name}");
        let cells = named.iter().map(ToString::to_string).collect();
        assert_eq!(refused(&result), [("rows".to_owned(), cells)], "{name}");
    }
}

#[test]
fn each_of_two_ranges_names_its_own_locked_rows() {
    let mut workbook = with_locked_rows(&[2]);
    let lower = r#"{"id":"lower","areas":["A3:G5"],"lockedWhen":"=$I3=\"Closed\""}"#;
    put_on_sheet(&mut workbook, "s1", "protectedRange", lower);
    write(&mut workbook, "Data!I3:I4", r#"[["Closed"],["Closed"]]"#);

    let result = in_part(&mut workbook, &paste(LETTERS));

    let expected = [("lower", "Data!A3:A4"), ("rows", "Data!A2")]
        .map(|(range, cells)| (range.to_owned(), vec![cells.to_owned()]));
    assert_eq!(refused(&result), expected);
    assert_eq!(
        column(&workbook, 0),
        ["a", "kept 2", "kept 3", "kept 4", "e"]
    );
}

#[test]
fn undo_and_redo_touch_only_the_rows_that_were_written() {
    let kept = ["kept 1", "kept 2", "kept 3", "kept 4", "kept 5"];
    let written = ["a", "b", "kept 3", "d", "e"];
    let mut workbook = with_locked_rows(&[3]);
    in_part(&mut workbook, &paste(LETTERS));
    assert_eq!(column(&workbook, 0), written);

    let undone = workbook.undo(&UndoOptions::default());
    assert_eq!(
        (undone.status, codes(&undone)),
        (EditStatus::Changed, vec![])
    );
    assert_eq!(column(&workbook, 0), kept);

    let redone = workbook.redo(&UndoOptions::default());
    assert_eq!(
        (redone.status, codes(&redone)),
        (EditStatus::Changed, vec![])
    );
    assert_eq!(column(&workbook, 0), written);
}

#[test]
fn a_locked_row_gets_no_warning_about_the_value_it_does_not_take() {
    let mut workbook = with_locked_rows(&[3]);
    let short = r#"{"id":"short","areas":["A1:A5"],"alert":{"style":"warning"},"condition":{"textLength":{"compare":{"less":2}}}}"#;
    put_on_sheet(&mut workbook, "s1", "validationRule", short);

    let long = r#"[["too long"],["b"],["too long"],["d"],["e"]]"#;
    let result = in_part(&mut workbook, &paste(long));

    let places = result.problems.iter().map(|problem| {
        let place = problem.location.as_ref().map(ToString::to_string);
        (problem.code, place.unwrap_or_default())
    });
    let of = |cell: &str| format!("Data!{cell}");
    assert_eq!(
        places.collect::<Vec<_>>(),
        [
            (ProblemCode::Locked, of("A3")),
            (ProblemCode::ValidationAlert, of("A1")),
        ]
    );
}

/// Whole rows, sorted by the first column, the last text first.
const SORT_ROWS: &str = r#"{"action":"sortRows","target":"Data!A1:H5","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;

#[test]
fn nobody_without_the_permission_changes_a_state() {
    let mut workbook = with_locked_rows(&[3]);
    let states = column(&workbook, 7);

    let alone = SORT_ROWS
        .replace("A1:H5", "H1:H5")
        .replace(r#""A""#, r#""H""#);
    let without_a_column = SORT_ROWS
        .replace("A1:H5", "B1:H5")
        .replace(r#""A""#, r#""H""#);
    for edit in [
        r#"{"action":"writeCells","target":"Data!H3","values":"Open"}"#,
        r#"{"action":"clearCells","target":"Data!H1:H5"}"#,
        r#"{"action":"moveCells","source":"Data!H3","startCell":"Data!I3"}"#,
        r#"{"action":"copyCells","source":"Data!H1","target":"Data!H3"}"#,
        r#"{"action":"insertCells","target":"Data!H3","shift":"down"}"#,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
        r#"{"action":"deleteCells","target":"Data!H:H"}"#,
        &alone,
        &without_a_column,
    ] {
        let result = all_or_nothing(&mut workbook, edit);
        assert_eq!(result.status, EditStatus::Refused, "{edit}: {result:?}");
        assert_eq!(column(&workbook, 7), states, "{edit}");
    }

    // Without a locked row, a state would still part from its row.
    let mut open = with_locked_rows(&[]);
    set_status(&mut open, "H2", r#""Waiting""#);
    for edit in [&alone, &without_a_column] {
        let result = all_or_nothing(&mut open, edit);
        assert_eq!(result.status, EditStatus::Refused, "{edit}: {result:?}");
    }

    set_status(&mut workbook, "H3", r#""Open""#);
    let written = in_part(&mut workbook, &paste(LETTERS));
    assert_eq!(codes(&written), []);
}

/// "kept 3" is locked before and afterwards, and no other row.
#[test]
fn a_lock_goes_with_its_row_through_inserts_deletions_and_sorts() {
    let insert = r#"{"action":"insertCells","target":"Data!2:2"}"#;
    let delete = r#"{"action":"deleteCells","target":"Data!1:1"}"#;
    // The last text comes first.
    for (edit, row) in [(insert, 4), (delete, 2), (SORT_ROWS, 2)] {
        let mut workbook = with_locked_rows(&[3]);
        if edit == delete {
            as_the_app(&mut workbook, edit);
        } else {
            write(&mut workbook, "Data!A1", r#""kept 0""#);
            write(&mut workbook, "Data!A5", r#""kept 2""#);
            make(&mut workbook, edit);
        }

        let result = in_part(&mut workbook, &paste(LETTERS));

        let place = format!("Data!A{row}");
        assert_eq!(
            refused(&result),
            [("rows".to_owned(), vec![place])],
            "{edit}"
        );
        assert_eq!(column(&workbook, 0)[row - 1], "kept 3", "{edit}");
    }
}

#[test]
fn a_sort_that_leaves_out_the_states_is_refused() {
    let mut workbook = with_locked_rows(&[3]);
    let without = SORT_ROWS.replace("A1:H5", "A1:G5");
    let result = all_or_nothing(&mut workbook, &without);
    assert_eq!(result.status, EditStatus::Refused);
    assert!(
        result.problems[0].message.contains("column H"),
        "{result:?}"
    );
}

/// Rows 1 and 2 are loaded, and nobody knows the states of the others.
#[test]
fn a_row_that_is_not_loaded_is_locked_and_says_so() {
    let mut store = CellStore::new();
    let sheet = store.new_paged_sheet(8, 5, 0, 1 << 20, 100).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_page_load();
    for (row, column) in (0..2).flat_map(|row| (0..8).map(move |column| (row, column))) {
        store.clear_cell(sheet, row, column, 0);
    }
    store.commit_sources();
    let mut workbook = Workbook::new(store, Opening::new(1));
    put_on_sheet(&mut workbook, "s1", "protectedRange", ROWS);

    let result = in_part(&mut workbook, &paste(LETTERS));

    assert_eq!(codes(&result), [ProblemCode::NotLoaded]);
    assert_eq!(
        refused(&result),
        [("rows".to_owned(), vec!["Data!A3:A5".to_owned()])]
    );
    assert_eq!(column(&workbook, 0)[..2], ["a", "b"]);
}
