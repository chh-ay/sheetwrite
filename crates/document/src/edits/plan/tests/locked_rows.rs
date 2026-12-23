//! Rows that a formula locks. The first cases come from #2034.

use std::collections::BTreeSet;

use super::model::{clear, skipping, write, Model};
use super::{problems, with_permission, written};
use crate::edits::apply::{check_edits, EditOptions};
use crate::edits::edit::edits_from_json;
use crate::edits::result::EditStatus;
use crate::problem::{ProblemCode, ProblemSeverity};

const ROWS: &str = r#"{"id":"rows","areas":["A1:A5"],"label":"Orders","permission":"office","lockedWhen":"=$F1=1"}"#;

/// Five rows with a text each. A 1 in column F locks a row.
fn with_locked_rows(locked: &[u32]) -> Model {
    let mut model = Model::default();
    for row in 0..5 {
        model = model.with("s1", (row, 0), &format!("Text(\"kept {row}\")"));
    }
    for &row in locked {
        model = model.with("s1", (row, 5), "Number(1.0)");
    }

    model
}

fn column_a(model: &Model) -> Vec<&str> {
    (0..5)
        .map(|row| {
            let held = model.cells.get(&("s1".to_owned(), row, 0));
            held.map_or("", |text| {
                text.trim_start_matches("Text(\"").trim_end_matches("\")")
            })
        })
        .collect()
}

/// `skip` makes the rest, names the locked places, and an undo doesn't write them.
/// Otherwise nothing is made.
fn assert_skipped(name: &str, model: &Model, edits: &str, expected: &[&str], places: &[&str]) {
    let mut skipped = model.clone();
    let result = skipped.apply_json(edits, &skipping());
    assert_eq!(result.status, EditStatus::Changed, "{name}");
    assert_eq!(column_a(&skipped), expected, "{name}");
    let reported = problems(&result);
    let named: Vec<_> = reported
        .iter()
        .map(|(code, _, at)| (*code, at.as_str()))
        .collect();
    let locked_places: Vec<_> = places
        .iter()
        .map(|place| (ProblemCode::Locked, *place))
        .collect();
    assert_eq!(named, locked_places, "{name}");

    // An undo writes what the edit wrote, so no locked row.
    let is_locked = |written_cells: &String| places.contains(&written_cells.as_str());
    assert!(!written(&result).iter().any(is_locked), "{name}");
    assert_eq!(skipped.undo, std::slice::from_ref(&model.cells), "{name}");

    let mut refused = model.clone();
    let whole = refused.apply_json(edits, &EditOptions::default());
    assert_eq!(whole.status, EditStatus::Refused, "{name}");
    assert_eq!(&refused, model, "{name}");
}

#[test]
fn writes_the_open_rows_and_names_the_others() {
    let paste = write("Data!A1:A5", r#"[["a"],["b"],["c"],["d"],["e"]]"#);
    let formulas = write("Data!A1:A5", r#"[["=1+1"],["b"],["=2+2"],["d"],["=3+3"]]"#);
    let cells = format!(
        "{},{},{}",
        write("Data!A1", "\"r0\""),
        write("Data!A3", "\"r2\""),
        write("Data!A5", "\"r4\"")
    );
    let clears = clear("Data!A1:A5");

    for (name, edits, locked, expected, places) in [
        (
            "middle row",
            &paste,
            &[2][..],
            ["a", "b", "kept 2", "d", "e"],
            &["Data!A3"][..],
        ),
        (
            "first row",
            &paste,
            &[0],
            ["kept 0", "b", "c", "d", "e"],
            &["Data!A1"],
        ),
        (
            "last row",
            &paste,
            &[4],
            ["a", "b", "c", "d", "kept 4"],
            &["Data!A5"],
        ),
        (
            "alternate rows",
            &paste,
            &[1, 3],
            ["a", "kept 1", "c", "kept 3", "e"],
            &["Data!A2", "Data!A4"],
        ),
        (
            "formulas",
            &formulas,
            &[2],
            ["=1+1", "b", "kept 2", "d", "=3+3"],
            &["Data!A3"],
        ),
        (
            "single cells",
            &cells,
            &[2, 3],
            ["r0", "kept 1", "kept 2", "kept 3", "r4"],
            &["Data!A3"],
        ),
        (
            "a clear",
            &clears,
            &[0, 1],
            ["kept 0", "kept 1", "", "", ""],
            &["Data!A1:A2"],
        ),
    ] {
        let model = with_locked_rows(locked).protect(ROWS);
        assert_skipped(name, &model, &format!("[{edits}]"), &expected, places);
    }
}

#[test]
fn each_range_names_its_own_rows() {
    let lower = r#"{"id":"lower","areas":["A3:A5"],"lockedWhen":"=$E3=1"}"#;
    let mut model = with_locked_rows(&[1]).protect(ROWS).protect(lower);
    for row in 1..4 {
        model = model.with("s1", (row, 4), "Number(1.0)");
    }

    let edit = write("Data!A1:A5", r#"[["a"],["b"],["c"],["d"],["e"]]"#);
    let result = model.apply_json(&format!("[{edit}]"), &skipping());
    let reported = result.problems.as_slice().iter();
    let named: Vec<_> = reported
        .map(|problem| {
            let range = problem.object.as_ref().unwrap();
            let cells = problem.location.as_ref().unwrap();
            format!("{} {cells}", range.id.as_str())
        })
        .collect();

    assert_eq!(named, ["rows Data!A2", "lower Data!A3:A4"]);
    assert_eq!(column_a(&model), ["a", "kept 1", "kept 2", "kept 3", "e"]);
}

/// Each edit counts for those after it. A list is planned as a whole, so it can't
/// say what a lock would give after an edit that changes it, and it doesn't guess.
#[test]
fn an_edit_after_one_that_can_change_its_lock_is_refused() {
    let options = EditOptions::default();
    let list = |edits: &[String]| format!("[{}]", edits.join(","));
    let row = write("Data!A1", "\"new\"");
    let status = write("Data!F1", "1");

    let mut finished = with_locked_rows(&[]).protect(ROWS);
    let result = finished.apply_json(&list(&[row.clone(), status.clone()]), &options);
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(column_a(&finished)[0], "new");

    let calculated = with_locked_rows(&[]).with("s1", (0, 5), "=E1");
    for (model, earlier) in [
        (with_locked_rows(&[]), status),
        (with_locked_rows(&[0]), clear("Data!F1")),
        (calculated, write("Data!E1", "1")),
    ] {
        let mut edited = model.protect(ROWS);
        let result = edited.apply_json(&list(&[earlier, row.clone()]), &options);
        assert_eq!(result.status, EditStatus::Refused);
        assert_eq!(
            problems(&result),
            [(ProblemCode::LockChanged, Some(1), "Data!A1".to_owned())]
        );
    }
}

#[test]
fn a_lock_without_a_clear_answer_stays_closed_and_says_why() {
    let edit = format!("[{}]", write("Data!A1:A2", "1"));
    let error = Model::default()
        .with("s1", (1, 5), "Error(Na)")
        .protect(ROWS);
    let loading = Model {
        not_loaded: BTreeSet::from([("s1".to_owned(), 1, 5)]),
        ..Model::default().protect(ROWS)
    };
    let text = Model::default()
        .with("s1", (1, 5), "Text(\"no\")")
        .protect(ROWS);
    let next_row = Model::default().protect(&ROWS.replace("$F1", "$F2"));
    let two_rows = Model::default().protect(&ROWS.replace("$F1", "$F1:$F2"));
    let table = Model::default().protect(&ROWS.replace("$F1", "[@Status]"));

    for (model, code, at, message) in [
        (
            with_locked_rows(&[1]).protect(ROWS),
            ProblemCode::Locked,
            "Data!A2",
            "Data!A2 is locked by the protected range Orders, because =$F2=1 is true.",
        ),
        (
            error,
            ProblemCode::Locked,
            "Data!A2",
            "Data!A2 is locked by the protected range Orders, because =$F2=1 gives #N/A.",
        ),
        (
            loading,
            ProblemCode::NotLoaded,
            "Data!A2",
            "Whether the protected range Orders locks Data!A2 depends on cells that aren't loaded yet.",
        ),
        (
            text,
            ProblemCode::Locked,
            "Data!A2",
            "Data!A2 is locked by the protected range Orders, because =$F2=1 gives a text and not TRUE or FALSE.",
        ),
        (
            two_rows,
            ProblemCode::Locked,
            "Data!A1:A2",
            "Data!A1:A2 is locked by the protected range Orders, because =$F1:$F2=1 reads another row or column than that of the cell.",
        ),
        (
            table,
            ProblemCode::Locked,
            "Data!A1:A2",
            "Data!A1:A2 is locked by the protected range Orders, because =[@Status]=1 doesn't name each cell that it reads.",
        ),
        (
            next_row,
            ProblemCode::Locked,
            "Data!A1:A2",
            "Data!A1:A2 is locked by the protected range Orders, because =$F2=1 reads another row or column than that of the cell.",
        ),
    ] {
        for options in [EditOptions::default(), skipping()] {
            let result = model.clone().apply_json(&edit, &options);
            assert_eq!(problems(&result), [(code, Some(0), at.to_owned())]);
            assert_eq!(result.problems.as_slice()[0].message, message);
        }
    }
}

/// A status that only the app changes, and its user can't undo.
#[test]
fn a_permission_for_one_call_opens_the_range_and_stays_out_of_the_undo_list() {
    let edit = format!("[{}]", write("Data!A1", "\"new\""));
    let model = with_locked_rows(&[0]).protect(ROWS);

    let mut by_app = model.clone();
    let result = by_app.apply_json(&edit, &with_permission("office"));
    assert_eq!(result.status, EditStatus::Changed);
    assert!(by_app.undo.is_empty());

    let mut by_user = Model {
        permissions: with_permission("office").permissions,
        ..model
    };
    let result = by_user.apply_json(&edit, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(by_user.undo.len(), 1);
}

/// What a grid asks for the selected cells, to grey out those that are closed.
#[test]
fn a_check_of_a_clear_names_the_closed_cells_of_a_selection() {
    let model = with_locked_rows(&[1, 3]).protect(ROWS);
    let selection = edits_from_json(&format!("[{}]", clear("Data!A1:B5"))).unwrap();

    let result = check_edits(selection, &model, &skipping());
    let reported = result.problems.as_slice().iter();
    let closed: Vec<_> = reported
        .filter(|problem| problem.severity == ProblemSeverity::Warning)
        .filter_map(|problem| Some(problem.location.as_ref()?.to_string()))
        .collect();
    assert_eq!(closed, ["Data!A2", "Data!A4"]);
}

#[test]
fn a_cell_without_an_answer_stays_locked() {
    let mut model = Model {
        answer_count_max: 2,
        ..with_locked_rows(&[]).protect(ROWS)
    };

    let result = model.apply_json(&format!("[{}]", clear("Data!A1:A5")), &skipping());
    assert_eq!(
        problems(&result),
        [(ProblemCode::Locked, Some(0), "Data!A3:A5".to_owned())]
    );
}
