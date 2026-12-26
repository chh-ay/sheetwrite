//! Joins of every kind and source parsing through the public interface.

mod support;

use sheetwrite_document::{from_json, ObjectId, QuerySource, QuerySteps};
use sheetwrite_queries::{execute, parse_source, Batch, Limits, Value};
use support::{columns_json, json_batch, json_source, steps, Columns};

fn join(kind: &str, keys: &[(&str, &str)]) -> QuerySteps {
    let pairs: Vec<String> = keys
        .iter()
        .map(|(left, right)| format!(r#"{{"leftColumnId":"{left}","rightColumnId":"{right}"}}"#))
        .collect();
    let list = pairs.join(",");
    steps(&format!(
        r#"{{"join":{{"queryId":"right","kind":"{kind}","keys":[{list}]}}}}"#
    ))
}

#[expect(clippy::unwrap_used, reason = "a test helper: the id is not empty")]
fn right_input(batch: Batch) -> [(ObjectId, Batch); 1] {
    [(ObjectId::new("right").unwrap(), batch)]
}

#[test]
fn all_join_kinds_match_null_and_duplicate_composite_keys() {
    let left_json = r#"[{"Key":null,"N":0},{"Key":"a","N":1},{"Key":"a","N":1},{"Key":"z","N":2}]"#;
    let right_json = r#"[{"RightKey":null,"RightN":0},{"RightKey":"a","RightN":1},{"RightKey":"a","RightN":1},{"RightKey":"a","RightN":3}]"#;

    for (kind, rows, width) in [
        ("inner", 5, 4),
        ("left", 6, 4),
        ("right", 6, 4),
        ("full", 7, 4),
        ("leftSemi", 3, 2),
        ("rightSemi", 3, 2),
        ("leftAnti", 1, 2),
        ("rightAnti", 1, 2),
    ] {
        let right = json_batch(
            right_json,
            &[("rk", "RightKey", "text"), ("rn", "RightN", "number")],
        );
        let left = json_batch(left_json, &[("key", "Key", "text"), ("n", "N", "number")]);
        let output = execute(
            left,
            &join(kind, &[("key", "rk"), ("n", "rn")]),
            &right_input(right),
            &Limits::default(),
        )
        .unwrap();

        assert_eq!(
            (output.row_count(), output.columns().len()),
            (rows, width),
            "{kind}"
        );

        if matches!(kind, "inner" | "full") {
            assert_eq!(output.value(0, 0).unwrap(), Value::Null);
        }

        if kind == "leftAnti" {
            assert_eq!(output.value(0, 0).unwrap(), Value::Text("z"));
        }

        if kind == "rightAnti" {
            assert_eq!(output.value(1, 0).unwrap(), Value::Number(3.0));
        }
    }
}

#[test]
fn join_growth_and_error_keys_fail_before_output() {
    const KEY: Columns<'_> = &[("key", "Key", "number")];

    let inner = join("inner", &[("key", "right")]);
    let right = json_batch(
        r#"[{"Right":1},{"Right":1}]"#,
        &[("right", "Right", "number")],
    );
    let inputs = right_input(right);
    let limits = Limits {
        max_rows: 2,
        ..Limits::default()
    };
    let left = json_batch(r#"[{"Key":1},{"Key":1}]"#, KEY);

    assert_eq!(
        execute(left, &inner, &inputs, &limits).unwrap_err().code,
        "limit"
    );

    let with_error = json_batch(r#"[{"Key":"bad"}]"#, KEY);
    let error = execute(with_error, &inner, &inputs, &Limits::default()).unwrap_err();

    assert_eq!(
        (error.code.as_str(), error.step, error.row),
        ("key-error", Some(0), Some(0))
    );
}

#[test]
fn join_byte_budget_counts_text_across_all_output_columns() {
    let limits = Limits {
        max_output_bytes: 300,
        ..Limits::default()
    };
    let text = "x".repeat(64);
    let bytes = format!(r#"[{{"Key":1,"A":"{text}","B":"{text}"}}]"#);
    let source = json_source(&[
        ("key", "Key", "number"),
        ("a", "A", "text"),
        ("b", "B", "text"),
    ]);
    let left = parse_source(bytes.as_bytes(), &source, &limits).unwrap();
    let right = json_batch(
        r#"[{"Right":1},{"Right":1}]"#,
        &[("right", "Right", "number")],
    );

    let inner = join("inner", &[("key", "right")]);
    let error = execute(left, &inner, &right_input(right), &limits).unwrap_err();

    assert_eq!(error.code, "limit");
}

#[test]
fn csv_quoting_json_path_dates_and_missing_fields_follow_schema() {
    let csv_columns = columns_json(&[("name", "Name", "text"), ("number", "Value", "number")]);
    let csv_source: QuerySource = from_json(&format!(
        r#"{{"csv":{{"sourceId":"s","columns":{csv_columns}}}}}"#
    ))
    .unwrap();
    let csv = parse_source(
        b"Name,Value\r\n\"a,b\",2\r\n\"line\nnext\",\r\n",
        &csv_source,
        &Limits::default(),
    )
    .unwrap();

    assert_eq!(csv.value(0, 0).unwrap(), Value::Text("a,b"));
    assert_eq!(csv.value(0, 1).unwrap(), Value::Text("line\nnext"));
    assert_eq!(csv.value(1, 1).unwrap(), Value::Null);

    let json_columns = columns_json(&[("date", "Date", "date"), ("time", "Time", "dateTime")]);
    let nested: QuerySource = from_json(&format!(
        r#"{{"json":{{"sourceId":"s","columns":{json_columns},"path":["result","records"]}}}}"#
    ))
    .unwrap();
    let json = parse_source(
        br#"{"ignored":[1,2],"result":{"records":[{"Date":"1970-01-02","Time":"1970-01-01T00:00:00.000001"},{}]}}"#,
        &nested,
        &Limits::default(),
    )
    .unwrap();

    assert_eq!(json.value(0, 0).unwrap(), Value::Date(1));
    assert_eq!(json.value(1, 0).unwrap(), Value::DateTime(1));
    assert_eq!(json.value(0, 1).unwrap(), Value::Null);
}

#[test]
fn malformed_sources_and_duplicate_definitions_are_rejected() {
    let source = json_source(&[("key", "Key", "text")]);

    for bytes in [
        br#"[{"Key":"a","Key":"b"}]"#.as_slice(),
        br"[] trailing".as_slice(),
        br"[null]".as_slice(),
    ] {
        assert!(parse_source(bytes, &source, &Limits::default()).is_err());
    }

    let batch = parse_source(br#"[{"Key":"a"}]"#, &source, &Limits::default()).unwrap();
    let twice = steps(r#"{"select":["key","key"]}"#);

    assert_eq!(
        execute(batch, &twice, &[], &Limits::default())
            .unwrap_err()
            .code,
        "duplicate-column"
    );

    // Output columns become the headers of a table, which are the same without case.
    let cased = json_source(&[("first", "Ä", "text"), ("second", "ä", "text")]);
    assert_eq!(
        parse_source(b"[]", &cased, &Limits::default())
            .unwrap_err()
            .code,
        "duplicate-column"
    );
}

/// A file from a Mac can store `é` as a letter and an accent.
#[test]
fn a_column_spelled_with_another_e_acute_is_reported_as_missing() {
    let (one_character, letter_and_accent) = ("Caf\u{e9}", "Cafe\u{301}");
    let columns = columns_json(&[("cafe", one_character, "text")]);
    let source: QuerySource = from_json(&format!(
        r#"{{"csv":{{"sourceId":"s","columns":{columns}}}}}"#
    ))
    .unwrap();

    let file = format!("{letter_and_accent}\nx\n");
    let records = format!(r#"[{{"{letter_and_accent}":"x"}}]"#);
    let json = json_source(&[("cafe", one_character, "text")]);
    for (text, declared) in [(file, source), (records, json)] {
        let issue = parse_source(text.as_bytes(), &declared, &Limits::default()).unwrap_err();

        assert_eq!(
            (issue.code.as_str(), issue.column.as_deref()),
            ("column", Some("cafe"))
        );
    }
}
