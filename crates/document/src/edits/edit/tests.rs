use super::{edits_from_json, Edit, EditAction};
use crate::problem::{Problem, ProblemCode};

fn problem(edit: &str) -> Problem {
    let valid = r#"{"action":"clearCells","target":"Data!A1"}"#;
    let problems = edits_from_json(&format!("[{valid},{edit}]"), Vec::new()).unwrap_err();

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
             null, {\"formula\": \"=A1\"} or {\"error\": \"#N/A\"}.",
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
    assert_eq!(unknown_field.hint, "The fields there are formula, error.");
}

#[test]
fn says_what_is_wrong_with_styles_and_parts() {
    let styled = |rest: &str| format!(r#"{{"action":"writeCells","target":"Data!A1",{rest}}}"#);
    let copied = |parts: &str| {
        format!(r#"{{"action":"copyCells","source":"Data!A1","target":"Data!B1","parts":{parts}}}"#)
    };
    let both = "edits[1].parts takes one of content and values, and one of styles, \
                stylesWithoutBorders and numberFormats.";

    assert_messages(&[
        (
            styled(r#""styles":[{},null],"cellStyles":[[2]]"#),
            ProblemCode::InvalidEdit,
            "edits[1].cellStyles[0][0] is 2, and styles has 2 entries, counted from 0.",
        ),
        (
            styled(r#""styles":[{}],"cellStyles":[["head"]]"#),
            ProblemCode::InvalidEdit,
            "edits[1].cellStyles[0][0] is a text, and takes a place in styles, such as 0, or null.",
        ),
        (
            styled(r#""values":[[1,2]],"styles":[{}],"cellStyles":[[0]]"#),
            ProblemCode::InvalidEdit,
            "edits[1].cellStyles needs as many rows and cells as values.",
        ),
        (
            styled(r#""values":5,"styles":[{}],"cellStyles":[[0]]"#),
            ProblemCode::InvalidEdit,
            "edits[1].cellStyles needs as many rows and cells as values.",
        ),
        (
            styled(r#""values":[[1]],"cellStyles":[[0]]"#),
            ProblemCode::InvalidEdit,
            "edits[1].styles is missing.",
        ),
        (
            styled(r#""styles":[{"bold":true}],"cellStyles":[[0]]"#),
            ProblemCode::UnknownField,
            "edits[1].styles[0].bold doesn't exist.",
        ),
        (
            copied(r#"["content","values"]"#),
            ProblemCode::InvalidEdit,
            both,
        ),
        (
            copied(r#"["styles","numberFormats"]"#),
            ProblemCode::InvalidEdit,
            both,
        ),
        (copied("[]"), ProblemCode::InvalidEdit, both),
    ]);
}

#[test]
fn a_known_edit_without_support_is_read_whatever_it_holds() {
    let edits = edits_from_json(
        r#"[{"action":"updateWorkbookSettings","any":1}]"#,
        Vec::new(),
    )
    .unwrap();

    assert!(matches!(
        edits.as_slice(),
        [Edit::NotSupported(EditAction::UpdateWorkbookSettings)]
    ));
}

#[test]
fn refuses_a_text_that_is_no_list_of_edits() {
    for text in ["", "{}", "null", "[1", "[] []"] {
        let problems = edits_from_json(text, Vec::new()).unwrap_err();
        let problem = &problems[0];
        assert_eq!(problem.code, ProblemCode::InvalidEdit, "{text}");
        assert_eq!(problem.edit_index, None, "{text}");
    }
}
