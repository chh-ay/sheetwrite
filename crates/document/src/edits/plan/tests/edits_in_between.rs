//! A peer's edit arrives after the check of a list and before it is made.

use super::model::{clear, write, Model};
use super::problems;
use crate::edits::apply::{check_edits, EditOptions};
use crate::edits::edit::edits_from_json;
use crate::edits::result::EditStatus;
use crate::problem::ProblemCode;

const ROWS: &str = r#"{"id":"rows","areas":["A1:A5"],"lockedWhen":"=$F1=1"}"#;
const SMALL: &str = r#"{"id":"small","areas":["B1:B5"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=$E1"}}}}"#;

fn expecting(revision: u32) -> EditOptions {
    EditOptions {
        expected_local_revision: Some(revision),
        ..EditOptions::default()
    }
}

/// What a peer writes isn't asked about locks or rules here.
fn after_peer(model: &Model, at: (u32, u32), content: &str) -> Model {
    let mut changed = model.clone().with("s1", at, content);
    changed.revision += 1;
    changed
}

#[test]
fn a_list_is_planned_again_on_the_workbook_as_it_is_now() {
    let model = Model::default()
        .protect(ROWS)
        .validate(SMALL)
        .with("s1", (0, 4), "Number(10.0)");

    for (edit, at, content, code) in [
        (
            write("Data!A1", "5"),
            (0, 5),
            "Number(1.0)",
            ProblemCode::Protected,
        ),
        (
            clear("Data!A1:A2"),
            (1, 5),
            "Number(1.0)",
            ProblemCode::Protected,
        ),
        (
            write("Data!B1", "5"),
            (0, 4),
            "Number(3.0)",
            ProblemCode::Validation,
        ),
    ] {
        let json = format!("[{edit}]");
        let before = model.clone().with("s1", (0, 0), "Number(2.0)");
        let checked = check_edits(
            edits_from_json(&json).unwrap(),
            &before,
            &EditOptions::default(),
        );
        assert_eq!(checked.status, EditStatus::Changed, "{json}");

        let changed = after_peer(&before, at, content);
        let mut edited = changed.clone();
        let result = edited.apply_json(&json, &EditOptions::default());
        assert_eq!(result.status, EditStatus::Refused, "{json}");
        assert_eq!(problems(&result)[0].0, code, "{json}");
        assert_eq!(edited, changed, "{json}");
    }
}

#[test]
fn a_peer_who_opens_a_row_lets_the_edit_through() {
    let locked = Model::default()
        .protect(ROWS)
        .with("s1", (0, 5), "Number(1.0)");
    let edit = format!("[{}]", write("Data!A1", "5"));
    let checked = check_edits(
        edits_from_json(&edit).unwrap(),
        &locked,
        &EditOptions::default(),
    );
    assert_eq!(checked.status, EditStatus::Refused);

    let mut opened = after_peer(&locked, (0, 5), "Number(0.0)");
    let result = opened.apply_json(&edit, &EditOptions::default());
    assert_eq!(result.status, EditStatus::Changed);
}

/// Also when the peer's edit has nothing to do with the cells of the list.
#[test]
fn an_expected_revision_refuses_the_list_after_any_other_edit() {
    let model = Model::default();
    let edit = format!("[{}]", write("Data!A1", "5"));
    let checked = check_edits(
        edits_from_json(&edit).unwrap(),
        &model,
        &EditOptions::default(),
    );
    let options = expecting(checked.local_revision);

    let mut same = model.clone();
    assert_eq!(same.apply_json(&edit, &options).status, EditStatus::Changed);

    let changed = after_peer(&model, (7, 3), "Number(1.0)");
    let mut edited = changed.clone();
    let result = edited.apply_json(&edit, &options);
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(result.was_applied, Some(false));
    assert_eq!(
        problems(&result),
        [(ProblemCode::WorkbookChanged, None, String::new())]
    );
    assert_eq!(edited, changed);
}
