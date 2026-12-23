use super::{edits_from_json, style_problem, Edit, EditAction};
use crate::problem::{Problem, ProblemCode};
use crate::record::from_json;
use crate::style::Style;

fn problem(edit: &str) -> Problem {
    let valid = r#"{"action":"clearCells","target":"Data!A1"}"#;
    let problems = edits_from_json(&format!("[{valid},{edit}]")).unwrap_err();

    let [problem] = problems.as_slice() else {
        panic!("one problem for {edit}");
    };
    assert_eq!(problem.edit_index, Some(1), "{edit}");
    problem.clone()
}

fn write(values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"Data!A1","values":{values}}}"#)
}

/// An edit, and the code and the message of its problem.
type Case<'m> = (String, ProblemCode, &'m str);

fn assert_messages(cases: &[Case<'_>]) {
    for (edit, code, message) in cases {
        let problem = problem(edit);
        assert_eq!((problem.code, problem.message.as_str()), (*code, *message));
    }
}

/// The call can be corrected from the message alone.
#[test]
fn says_which_edit_is_wrong_and_why() {
    let cases = [
        (
            r#"{"action":"writeCell","target":"Data!A1"}"#.to_owned(),
            ProblemCode::UnknownEdit,
            r#"edits[1].action is "writeCell", which doesn't exist."#,
        ),
        (
            r#"{"target":"Data!A1"}"#.to_owned(),
            ProblemCode::UnknownEdit,
            "edits[1] has no action.",
        ),
        (
            "7".to_owned(),
            ProblemCode::UnknownEdit,
            "edits[1] is a number, not an edit.",
        ),
        (
            r#"{"action":"writeCells","target":"Data!A1"}"#.to_owned(),
            ProblemCode::InvalidEdit,
            "edits[1].values is missing.",
        ),
        (
            r#"{"action":"clearCells","target":"Data!A1","sheet":"Data"}"#.to_owned(),
            ProblemCode::UnknownField,
            "edits[1].sheet doesn't exist.",
        ),
        (
            r#"{"action":"clearCells","target":"Data!B"}"#.to_owned(),
            ProblemCode::InvalidAddress,
            "edits[1].target: B is a whole column or row.",
        ),
    ];

    assert_messages(&cases);

    let hint_for = |edit: &str| problem(edit).hint;
    assert_eq!(
        hint_for(r#"{"action":"clearCells","target":"Data!B"}"#),
        "Write B:B for all of it."
    );
}

#[test]
fn says_which_value_is_wrong_and_what_can_be_there() {
    assert_messages(&[
        (
            write("[1,2,3]"),
            ProblemCode::InvalidEdit,
            "edits[1].values[0] is a number, and values takes rows: [[1, 2, 3]] is one row, \
             and [[1], [2], [3]] is one column.",
        ),
        (
            write("[[1,2],[3]]"),
            ProblemCode::InvalidEdit,
            "edits[1].values[1] has the length 1, and values[0] has 2.",
        ),
        (
            write(r#"[[1,2],[3,{"value":4}]]"#),
            ProblemCode::UnknownField,
            "edits[1].values[1][1].value doesn't exist.",
        ),
        (
            write("[[1],[[2]]]"),
            ProblemCode::InvalidEdit,
            "edits[1].values[1][0] is a list, and a cell takes a number, a text, true, false, \
             null, {\"text\": \"=x\"} or {\"error\": \"#N/A\"}.",
        ),
        (
            write(r##"[[1],[{"error":"#OOPS!"}]]"##),
            ProblemCode::InvalidEdit,
            "edits[1].values[1][0] names no error, and Excel's look like #N/A.",
        ),
        (
            write(&format!("\"{}\"", "x".repeat(40_000))),
            ProblemCode::InvalidEdit,
            "edits[1].values has 40000 characters, and a cell can have 32767.",
        ),
    ]);

    let unknown_field = problem(&write(r#"[[{"value":4}]]"#));
    assert_eq!(unknown_field.hint, "The fields there are text, error.");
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

#[test]
fn a_flat_style_is_told_where_the_property_stands() {
    let told = |json: &str| {
        let error = from_json::<Style>(json).unwrap_err();
        let problem = style_problem(&error);
        (problem.message, problem.hint)
    };

    assert_eq!(
        told(r#"{"bold":true}"#),
        (
            "style.bold doesn't exist.".to_owned(),
            "In a style, it is font.bold.".to_owned()
        )
    );
    assert_eq!(
        told(r##"{"backgroundColor":"#ff0000"}"##).1,
        "In a style, it is fill.solid."
    );
    assert_eq!(
        told(r#"{"sparkle":true}"#).1,
        "The fields there are numberFormat, font, fill, borders, alignment, protection."
    );
}
