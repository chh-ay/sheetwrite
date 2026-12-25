use sheetwrite_base::CellError;

use super::{CellInput, CellInputs};
use crate::edits::edit::{edits_from_json, Edit};

fn values(json: &str) -> Option<CellInputs> {
    let text = format!(r#"[{{"action":"writeCells","target":"Data!A1","values":{json}}}]"#);
    match edits_from_json(&text).ok()?.pop()? {
        Edit::WriteCells { values, .. } => Some(values),
        Edit::ClearCells { .. }
        | Edit::EnterText { .. }
        | Edit::SetCellStyle { .. }
        | Edit::SetRowLayout { .. }
        | Edit::AddSheet(_)
        | Edit::RemoveSheet { .. }
        | Edit::UpdateSheetSettings { .. }
        | Edit::MergeCells { .. }
        | Edit::SetLinkedValues { .. }
        | Edit::BreakLinks { .. }
        | Edit::SetObject(_)
        | Edit::RemoveObject(_)
        | Edit::NotSupported(_) => None,
    }
}

fn one(json: &str) -> Option<CellInput<'static>> {
    match values(json)? {
        CellInputs::One(value) => Some(value),
        CellInputs::Block(_) | CellInputs::Nothing => None,
    }
}

#[test]
fn a_text_stays_a_text_also_with_an_equals_sign_in_front() {
    let text = |text: &'static str| Some(CellInput::Text(text.into()));

    assert_eq!(one("null"), Some(CellInput::Blank));
    assert_eq!(one("-0.5"), Some(CellInput::Number(-0.5)));
    assert_eq!(one("false"), Some(CellInput::Bool(false)));
    assert_eq!(
        one(r#"{"formula":"=A1"}"#),
        Some(CellInput::Formula("=A1".into()))
    );
    assert_eq!(
        one(r##"{"error":"#N/A"}"##),
        Some(CellInput::Error(CellError::Na))
    );

    assert_eq!(one(r#""=A1""#), text("=A1"));
    assert_eq!(one(r#"" =A1""#), text(" =A1"));
    assert_eq!(one(r#""1/2""#), text("1/2"));
    assert_eq!(one(r##""#N/A""##), text("#N/A"));
}

#[test]
fn refuses_what_no_cell_can_hold() {
    let long_text = format!("\"{}\"", "x".repeat(32_768));
    let long_formula = format!(r#"{{"formula":"={}"}}"#, "1".repeat(8_192));

    for wrong in [
        "1e999",
        "{}",
        r##"{"formula":"=A1","error":"#N/A"}"##,
        r#"{"formula":"A1"}"#,
        r#"{"formula":"="}"#,
        "[[],[1]]",
        "[1,2]",
        "[[[1]]]",
        &long_text,
        &long_formula,
    ] {
        let shown: String = wrong.chars().take(30).collect();
        assert!(values(wrong).is_none(), "{shown}");
    }

    // A long first row must not make room for a million short ones.
    let first = vec!["1"; 16_384].join(",");
    let rows = vec!["[]"; 100_000].join(",");
    assert!(values(&format!("[[{first}],{rows}]")).is_none());
}

#[test]
fn rows_without_cells_are_no_fault() {
    for empty in ["[]", "[[]]", "[[],[]]"] {
        assert!(
            matches!(values(empty), Some(CellInputs::Nothing)),
            "{empty}"
        );
    }
}
