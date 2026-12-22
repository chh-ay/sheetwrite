use super::{edits_from_json, Edit, EditAction};
use crate::problem::{Problem, ProblemCode};

fn problem(edit: &str) -> Problem {
    let valid = r#"{"action":"clearCells","target":"Data!A1"}"#;
    let problems = edits_from_json(&format!("[{valid},{edit}]")).unwrap_err();

    let [problem] = problems.as_slice() else {
        panic!("one problem for {edit}");
    };
    assert_eq!(problem.edit_index, Some(1), "{edit}");
    problem.clone()
}

#[test]
fn names_the_edit_and_the_field_that_is_wrong() {
    let cases = [
        (
            r#"{"action":"writeCell","target":"Data!A1"}"#,
            ProblemCode::UnknownEdit,
            "The edit has no action that exists.",
        ),
        (
            r#"{"target":"Data!A1"}"#,
            ProblemCode::UnknownEdit,
            "The edit has no action that exists.",
        ),
        (
            "7",
            ProblemCode::UnknownEdit,
            "The edit has no action that exists.",
        ),
        (
            r#"{"action":"writeCells","target":"Data!A1"}"#,
            ProblemCode::InvalidEdit,
            "The field values is missing.",
        ),
        (
            r#"{"action":"clearCells","target":"Data!A1","sheet":"Data"}"#,
            ProblemCode::UnknownField,
            "The edit has no field sheet.",
        ),
        (
            r#"{"action":"clearCells","target":"Data!B"}"#,
            ProblemCode::InvalidAddress,
            "target: B is a whole column or row.",
        ),
        (
            r#"{"action":"writeCells","target":"Data!A1","values":[[1,2],[3]]}"#,
            ProblemCode::InvalidEdit,
            "The field values[1] holds a value it can't have.",
        ),
        (
            r##"{"action":"writeCells","target":"Data!A1","values":[[1],[{"error":"#OOPS!"}]]}"##,
            ProblemCode::InvalidEdit,
            "The field values[1][0] holds a value it can't have.",
        ),
    ];

    for (edit, code, message) in cases {
        let problem = problem(edit);
        assert_eq!(
            (problem.code, problem.message.as_str()),
            (code, message),
            "{edit}"
        );
    }

    let hint = problem(r#"{"action":"clearCells","target":"Data!B"}"#).hint;
    assert_eq!(hint, "Write B:B for all of it.");
}

#[test]
fn a_known_edit_without_support_is_read_whatever_it_holds() {
    let edits = edits_from_json(r#"[{"action":"insertCells","target":"Data!3:3"}]"#).unwrap();

    assert!(matches!(
        edits.as_slice(),
        [Edit::NotSupported(EditAction::InsertCells)]
    ));
}

#[test]
fn refuses_a_text_that_is_no_list_of_edits() {
    for text in ["", "{}", "null", "[1", "[] []"] {
        let problems = edits_from_json(text).unwrap_err();
        let problem = &problems.as_slice()[0];
        assert_eq!(problem.code, ProblemCode::InvalidEdit, "{text}");
        assert_eq!(problem.edit_index, None, "{text}");
    }
}
