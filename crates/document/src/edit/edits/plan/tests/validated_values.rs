//! Values that validation rules refuse or warn about.

use std::collections::BTreeSet;

use super::model::{clear, skipping, write, Model};
use super::{problems, written};
use crate::cells::cell_block::BlockSize;
use crate::edit::edits::apply::EditOptions;
use crate::edit::edits::result::EditResult;
use crate::edit::edits::result::EditStatus;
use crate::problem::{ProblemCode, ProblemSeverity};

/// A rule for A1:A3 of the first sheet. It refuses values unless it says otherwise.
fn with_rule(fields: &str) -> Model {
    let alert = if fields.contains("\"alert\"") {
        ""
    } else {
        r#""alert":{"style":"stop"},"#
    };

    Model::default().validate(&format!(
        r#"{{"id":"v1","areas":["A1:A3"],{alert}{fields}}}"#
    ))
}

fn apply(model: &mut Model, edit: &str, options: &EditOptions) -> EditResult {
    model.apply_json(&format!("[{edit}]"), options)
}

fn is_accepted(condition: &str, value: &str) -> bool {
    let mut model = with_rule(&format!(r#""condition":{condition}"#));
    let result = apply(
        &mut model,
        &write("Data!A2", value),
        &EditOptions::default(),
    );

    result.status == EditStatus::Changed
}

#[test]
fn each_kind_of_rule_takes_its_own_values() {
    let formula = r#"{"formula":"=A1>5"}"#;
    let one_of = r#"{"list":{"items":{"values":["Yes",2,true]}}}"#;
    let whole = r#"{"wholeNumber":{"compare":{"between":{"min":1,"max":3}}}}"#;
    let outside = r#"{"decimal":{"compare":{"notBetween":{"min":1,"max":3}}}}"#;
    let long = r#"{"textLength":{"compare":{"greaterOrEqual":3}}}"#;

    for (condition, taken, refused) in [
        // A list compares texts, and a number is one too.
        (
            one_of,
            &["\"yes\"", "2", "\"2\"", "true", "\"TRUE\""][..],
            &["\"no\"", "3", "false", "\"\""][..],
        ),
        (
            r#"{"list":{"items":{"values":["Yes"]},"allowOthers":true}}"#,
            &["\"no\"", "3"],
            &[],
        ),
        (whole, &["1", "3"], &["0", "4", "1.5", "\"2\"", "true"]),
        (outside, &["0.9", "3.1"], &["1", "2.5", "3", "\"5\""]),
        (r#"{"date":{}}"#, &["45000", "0.5"], &["\"today\"", "true"]),
        (r#"{"time":{"compare":{"less":0.5}}}"#, &["0.25"], &["0.5"]),
        // Excel counts the digits of a number.
        (
            long,
            &["\"abc\"", "123", "1.5"],
            &["\"ab\"", "\"éé\"", "12", "true"],
        ),
        (formula, &["6"], &["5", "\"six\""]),
        (r#"{"checkbox":{}}"#, &["true", "false"], &["1", "\"TRUE\""]),
        (
            r#"{"checkbox":{"checked":"done"}}"#,
            &["\"done\"", "false"],
            &["true", "0"],
        ),
        (
            r#"{"checkbox":{"checked":"done","unchecked":0}}"#,
            &["\"done\"", "0"],
            &["\"Done\"", "true", "1"],
        ),
    ] {
        for value in taken {
            assert!(is_accepted(condition, value), "{condition} takes {value}");
        }
        for value in refused {
            assert!(
                !is_accepted(condition, value),
                "{condition} refuses {value}"
            );
        }
        // As in Excel, a rule says nothing about formulas and errors.
        for value in [r#"{"formula":"=1+1"}"#, r##"{"error":"#N/A"}"##] {
            assert!(is_accepted(condition, value), "{condition} takes {value}");
        }
    }
}

#[test]
fn a_blank_cell_passes_unless_the_rule_refuses_it() {
    let whole = r#""condition":{"wholeNumber":{}}"#;
    let own = r#""condition":{"formula":"=A1>5"}"#;
    let refusing = |fields: &str| format!(r#"{fields},"refuseBlank":true"#);

    for (fields, takes_null, takes_clear) in [
        (whole.to_owned(), true, true),
        (refusing(whole), false, false),
        (own.to_owned(), true, true),
        // A formula sees a blank cell that is written, and isn't asked at a clear.
        (refusing(own), false, true),
        (refusing(r#""prompt":{"title":"Any"}"#), true, true),
        (
            refusing(r#""condition":{"list":{"items":{"values":["a"]},"allowOthers":true}}"#),
            true,
            true,
        ),
    ] {
        for (edit, is_taken) in [
            (write("Data!A1", "null"), takes_null),
            (clear("Data!A1:C8"), takes_clear),
        ] {
            let mut model = with_rule(&fields).with("s1", (0, 0), "Number(7.0)");
            let result = apply(&mut model, &edit, &EditOptions::default());
            assert_eq!(
                result.status == EditStatus::Changed,
                is_taken,
                "{fields} {edit}"
            );
        }
    }
}

#[test]
fn the_style_of_the_alert_decides_what_happens_to_the_value() {
    let edit = write("Data!A1:A4", "[[1],[9],[8],[9]]");

    for (alert, status, code, severity) in [
        (
            "",
            EditStatus::Refused,
            ProblemCode::Validation,
            ProblemSeverity::Error,
        ),
        (
            r#""alert":{"style":"warning"},"#,
            EditStatus::Changed,
            ProblemCode::ValidationAlert,
            ProblemSeverity::Warning,
        ),
        (
            r#""alert":{"style":"information"},"#,
            EditStatus::Changed,
            ProblemCode::ValidationAlert,
            ProblemSeverity::Info,
        ),
    ] {
        let rule = format!(r#"{alert}"condition":{{"wholeNumber":{{"compare":{{"less":5}}}}}}"#);
        let mut model = with_rule(&rule);
        let result = apply(&mut model, &edit, &EditOptions::default());

        assert_eq!(result.status, status, "{alert}");
        assert_eq!(
            problems(&result),
            [(code, Some(0), "Data!A2:A3".to_owned())]
        );
        assert_eq!(result.problems.as_slice()[0].severity, severity, "{alert}");
        assert_eq!(model.cells.len(), if alert.is_empty() { 0 } else { 4 });
    }

    let silent = r#""alert":{"style":"stop","off":true},"condition":{"wholeNumber":{}}"#;
    let result = apply(
        &mut with_rule(silent),
        &write("Data!A1", "\"x\""),
        &EditOptions::default(),
    );
    assert_eq!(result.status, EditStatus::Changed);
    assert!(result.problems.is_empty());
}

#[test]
fn skip_leaves_a_refused_value_out_and_writes_the_rest() {
    let mut model = with_rule(r#""condition":{"wholeNumber":{"compare":{"less":5}}}"#);
    let edit = write("Data!A1:B3", r#"[[1,"a"],[9,"b"],[2,"c"]]"#);

    let result = apply(&mut model, &edit, &skipping());
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(
        problems(&result),
        [(ProblemCode::Validation, Some(0), "Data!A2".to_owned())]
    );
    assert_eq!(
        result.problems.as_slice()[0].severity,
        ProblemSeverity::Warning
    );
    assert_eq!(written(&result), ["Data!A1:B1", "Data!B2", "Data!A3:B3"]);
}

/// From #2034: a locked row isn't written, so nothing is said about its value.
#[test]
fn warnings_name_only_the_rows_that_are_written() {
    let locked = r#"{"id":"rows","areas":["A1:A3"],"lockedWhen":"=$F1=1"}"#;
    let mut model = with_rule(r#""alert":{"style":"warning"},"condition":{"wholeNumber":{}}"#)
        .protect(locked)
        .with("s1", (1, 5), "Number(1.0)");

    let result = apply(
        &mut model,
        &write("Data!A1:A3", r#"[["a"],["b"],["c"]]"#),
        &skipping(),
    );
    assert_eq!(
        problems(&result),
        [
            (ProblemCode::Locked, Some(0), "Data!A2".to_owned()),
            (ProblemCode::ValidationAlert, Some(0), "Data!A1".to_owned()),
            (ProblemCode::ValidationAlert, Some(0), "Data!A3".to_owned()),
        ]
    );
}

#[test]
fn a_message_says_what_the_cell_takes_and_what_it_got() {
    let texts = r#"{"list":{"items":{"values":["a","b","c","d","e","f","g"]}}}"#;

    for (condition, values, message) in [
        (
            texts,
            "\"x\"",
            r#"Data!A2 takes one of "a", "b", "c", "d", "e" and 2 more, not "x"."#,
        ),
        (
            r#"{"list":{"items":{"source":"=$E$1:$E$3"}}}"#,
            "7",
            "Data!A2 takes a value from the list =$E$1:$E$3, not 7.",
        ),
        (
            r#"{"wholeNumber":{"compare":{"between":{"min":1,"max":"=$F1"}}}}"#,
            "1.5",
            "Data!A2 takes a whole number from 1 to =$F2, not 1.5.",
        ),
        (
            r#"{"date":{"compare":{"greater":45000}}}"#,
            "44000",
            "Data!A2 takes a date, as Excel's number of a day, above 45000, not 44000.",
        ),
        (
            r#"{"textLength":{}}"#,
            "true",
            "Data!A2 takes a text, not TRUE.",
        ),
        (
            r#"{"formula":"=A1>5"}"#,
            "2",
            "Data!A2 takes a value for which =A2>5 is true, not 2.",
        ),
        (
            r#"{"checkbox":{}}"#,
            "1",
            "Data!A2 takes TRUE or FALSE, not 1.",
        ),
    ] {
        let mut model = with_rule(&format!(r#""condition":{condition}"#));
        let result = apply(
            &mut model,
            &write("Data!A2", values),
            &EditOptions::default(),
        );
        assert_eq!(result.problems.as_slice()[0].message, message);
    }

    let own = r#""condition":{"decimal":{}},"alert":{"style":"stop","title":"Price","message":"Only prices."}"#;
    let result = apply(
        &mut with_rule(own),
        &write("Data!A1:A2", "\"free\""),
        &EditOptions::default(),
    );
    let problem = &result.problems.as_slice()[0];
    assert_eq!(
        problem.message,
        r#"Data!A1:A2 takes a number. Data!A1 gets "free". The rule says: Only prices."#
    );
    assert_eq!(
        problem.object.as_ref().unwrap().name.as_deref(),
        Some("Price")
    );
}

/// Only a rule that refuses has to know.
#[test]
fn a_value_that_cannot_be_checked_yet_is_refused_unless_the_rule_only_warns() {
    let list = r#""condition":{"list":{"items":{"source":"=$E$1:$E$3"}}}"#;
    let bound = r#""condition":{"decimal":{"compare":{"less":"=$E1"}}}"#;

    for (rule, style, status) in [
        (list, "stop", EditStatus::Refused),
        (bound, "stop", EditStatus::Refused),
        (list, "warning", EditStatus::Changed),
        (bound, "information", EditStatus::Changed),
    ] {
        let mut model = with_rule(&format!(r#"{rule},"alert":{{"style":"{style}"}}"#));
        model.not_loaded = BTreeSet::from([("s1".to_owned(), 0, 4)]);
        let result = apply(&mut model, &write("Data!A1", "1"), &EditOptions::default());

        assert_eq!(result.status, status, "{rule} {style}");
        assert_eq!(
            problems(&result),
            [(ProblemCode::NotLoaded, Some(0), "Data!A1".to_owned())]
        );
    }
}

#[test]
fn a_value_without_an_answer_is_refused() {
    let mut model = Model {
        answer_count_max: 2,
        ..with_rule(r#""condition":{"formula":"=A1>5"}"#)
    };

    let result = apply(&mut model, &write("Data!A1:A3", "6"), &skipping());
    let last = [(ProblemCode::Validation, Some(0), "Data!A3".to_owned())];
    assert_eq!(problems(&result), last);

    // A bound that is a number needs no answer.
    let bounds = r#""condition":{"decimal":{"compare":{"between":{"min":1,"max":"=$F$1"}}}}"#;
    let mut bounded = Model {
        answer_count_max: 2,
        ..with_rule(bounds).with("s1", (0, 5), "Number(9.0)")
    };
    let result = apply(&mut bounded, &write("Data!A1:A3", "6"), &skipping());
    assert_eq!(problems(&result), last);
}

#[test]
fn a_bound_that_is_no_number_lets_every_number_pass() {
    for kind in ["between", "notBetween"] {
        let compare = format!(r#"{{"{kind}":{{"min":1,"max":"=$F$1"}}}}"#);
        let rule = format!(r#""condition":{{"decimal":{{"compare":{compare}}}}}"#);
        let mut model = with_rule(&rule).with("s1", (0, 5), "Text(\"many\")");
        for value in ["0", "5"] {
            let result = apply(
                &mut model,
                &write("Data!A1", value),
                &EditOptions::default(),
            );
            assert_eq!(result.status, EditStatus::Changed, "{kind} {value}");
        }
    }
}

/// More cells than are asked about at once.
#[test]
fn a_wrong_value_is_found_in_every_part_of_a_large_block() {
    let json =
        r#"{"id":"v1","areas":["A1:A200000"],"alert":{"style":"stop"},"condition":{"decimal":{}}}"#;
    let mut large = Model {
        size: BlockSize::new(200_000, 1).unwrap(),
        unsaved_cells_max: usize::MAX,
        ..Model::default().validate(json)
    };
    let rows: Vec<&str> = (0..200_000_u32)
        .map(|row| if row % 90_000 == 5 { "[\"x\"]" } else { "[1]" })
        .collect();
    let edit = format!("[{}]", write("Data!A1", &format!("[{}]", rows.join(","))));

    let result = large.check_json(&edit, &skipping());
    let named: Vec<String> = problems(&result).into_iter().map(|(_, _, at)| at).collect();
    assert_eq!(named, ["Data!A6", "Data!A90006", "Data!A180006"]);
}

/// Paste and fill, as in Excel. A lock holds for them too.
#[test]
fn a_call_can_leave_out_validation_but_not_the_locks() {
    let options = EditOptions {
        ignores_validation: true,
        ..EditOptions::default()
    };
    let mut model = with_rule(r#""refuseBlank":true,"condition":{"wholeNumber":{}}"#);

    let result = apply(&mut model, &write("Data!A1:A2", "\"x\""), &options);
    assert_eq!(result.status, EditStatus::Changed);
    assert!(result.problems.is_empty());
    let cleared = apply(&mut model, &clear("Data!A1"), &options);
    assert_eq!(cleared.status, EditStatus::Changed);

    let mut locked = model.protect(r#"{"id":"r1","areas":["A1:A3"]}"#);
    let refused = apply(&mut locked, &write("Data!A1", "1"), &options);
    assert_eq!(problems(&refused)[0].0, ProblemCode::Protected);
}
