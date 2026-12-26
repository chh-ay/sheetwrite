//! Steps run end to end on parsed sources: filters, projections, conversions and folds.

mod support;

use sheetwrite_document::query::QuerySteps;
use sheetwrite_queries::{execute, parse_source, Batch, Limits, Value};
use support::{json_batch, json_source, steps, Columns};

const KEY_AND_VALUE: Columns<'_> = &[("key", "Key", "text"), ("value", "Value", "number")];

fn compare(operator: &str, value: &str) -> String {
    format!(r#"{{"compare":{{"columnId":"value","operator":"{operator}","value":{value}}}}}"#)
}

fn change_type(column: &str, kind: &str, turns_errors_into_null: bool) -> String {
    format!(
        r#"{{"changeType":{{"columnId":"{column}","type":"{kind}","turnsErrorsIntoNull":{turns_errors_into_null}}}}}"#
    )
}

fn rename(columns: &[(&str, &str)]) -> QuerySteps {
    let renames: Vec<String> = columns
        .iter()
        .map(|(id, name)| format!(r#"{{"columnId":"{id}","name":"{name}"}}"#))
        .collect();
    steps(&format!(r#"{{"rename":[{}]}}"#, renames.join(",")))
}

#[expect(
    clippy::unwrap_used,
    reason = "a test helper: a failed run fails the test"
)]
fn query(source: &str, list: &str) -> Batch {
    let batch = json_batch(source, KEY_AND_VALUE);

    execute(batch, &steps(list), &[], &Limits::default()).unwrap()
}

#[test]
fn filter_project_rename_and_convert_preserve_identity() {
    let list = [
        format!(r#"{{"filter":{}}}"#, compare("greater", "2")),
        r#"{"select":["value","key"]}"#.to_owned(),
        r#"{"rename":[{"columnId":"value","name":"Amount"}]}"#.to_owned(),
        change_type("value", "text", false),
    ];
    let output = query(
        r#"[{"Key":"b","Value":2},{"Key":null,"Value":4},{"Key":"a","Value":3}]"#,
        &list.join(","),
    );

    assert_eq!(output.row_count(), 2);
    assert_eq!(output.columns()[0].id().as_str(), "value");
    assert_eq!(output.columns()[0].name(), "Amount");
    assert_eq!(output.value(0, 0).unwrap(), Value::Text("4"));
    assert_eq!(output.value(1, 0).unwrap(), Value::Null);
    assert_eq!(output.value(1, 1).unwrap(), Value::Text("a"));
}

#[test]
fn renames_may_swap_names_but_not_clash() {
    let ids: Vec<String> = (0..12).map(|index| format!("c{index}")).collect();
    let run = |renames: &[(&str, &str)]| {
        let columns: Vec<_> = ids
            .iter()
            .map(|id| (id.as_str(), id.as_str(), "number"))
            .collect();
        let batch = json_batch("[]", &columns);
        execute(batch, &rename(renames), &[], &Limits::default()).map_err(|issue| issue.code)
    };
    let with_names = |names: [&'static str; 10]| -> Vec<(&str, &str)> {
        ids.iter().map(String::as_str).zip(names).collect()
    };

    assert!(run(&[("c0", "c1"), ("c1", "c0")]).is_ok());
    assert!(run(&with_names([
        "c1", "c0", "a", "b", "d", "e", "f", "g", "h", "i"
    ]))
    .is_ok());
    for clash in [
        vec![("c0", "C1")],
        vec![("c0", " ")],
        vec![("c0", "Ä"), ("c1", "ä")],
        vec![("c0", "Maße"), ("c1", "MASSE")],
        with_names(["a", "b", "d", "e", "f", "g", "h", "i", "j", "C11"]),
    ] {
        assert_eq!(run(&clash).unwrap_err(), "duplicate-column", "{clash:?}");
    }
}

#[test]
fn grouping_keeps_null_keys_and_empty_aggregates() {
    let output = query(
        r#"[{"Key":null,"Value":null},{"Key":null,"Value":null},{"Key":"a","Value":2},{"Key":"a","Value":4}]"#,
        r#"{"group":{"keyColumnIds":["key"],"aggregates":[
            {"id":"sum","name":"Sum","summary":{"sum":"value"}},
            {"id":"avg","name":"Mean","summary":{"average":"value"}},
            {"id":"count","name":"Count","summary":{"rowCount":true}},
            {"id":"nonNull","name":"NonNull","summary":{"valueCount":"value"}},
            {"id":"min","name":"Minimum","summary":{"min":"value"}},
            {"id":"max","name":"Maximum","summary":{"max":"value"}}
        ]}}"#,
    );

    assert_eq!(output.row_count(), 2);
    let number = Value::Number;
    for (row, expected) in [
        [
            Value::Null,
            Value::Null,
            Value::Null,
            number(2.0),
            number(0.0),
            Value::Null,
            Value::Null,
        ],
        [
            Value::Text("a"),
            number(6.0),
            number(3.0),
            number(2.0),
            number(2.0),
            number(2.0),
            number(4.0),
        ],
    ]
    .iter()
    .enumerate()
    {
        for (column, value) in expected.iter().enumerate() {
            assert_eq!(
                output.value(column, row).unwrap(),
                *value,
                "{column}, {row}"
            );
        }
    }
}

#[test]
fn min_and_max_order_mixed_values_as_excel_does() {
    let source = json_batch(
        r#"[{"Value":false},{"Value":"a"},{"Value":3}]"#,
        &[("value", "Value", "mixed")],
    );
    let fold = steps(
        r#"{"group":{"keyColumnIds":[],"aggregates":[
            {"id":"min","name":"Minimum","summary":{"min":"value"}},
            {"id":"max","name":"Maximum","summary":{"max":"value"}}
        ]}}"#,
    );

    let output = execute(source, &fold, &[], &Limits::default()).unwrap();

    assert_eq!(output.value(0, 0).unwrap(), Value::Number(3.0));
    assert_eq!(output.value(1, 0).unwrap(), Value::Text("a"));
}

#[test]
fn a_change_of_type_can_clear_earlier_errors() {
    for kind in ["number", "text", "mixed"] {
        let list = [
            change_type("key", "number", false),
            change_type("key", kind, true),
        ];
        let output = query(r#"[{"Key":"bad","Value":1}]"#, &list.join(","));

        assert_eq!(output.value(0, 0).unwrap(), Value::Null, "{kind}");
    }
}

#[test]
fn unpivot_omits_nulls_and_preserves_mixed_types() {
    let output = query(
        r#"[{"Key":"a","Value":2},{"Key":null,"Value":null}]"#,
        r#"{"unpivot":{"columnIds":["key","value"],"nameColumn":{"id":"attribute","name":"Attribute"},"valueColumn":{"id":"result","name":"Result"}}}"#,
    );

    assert_eq!(output.row_count(), 2);
    assert_eq!(output.value(0, 0).unwrap(), Value::Text("Key"));
    assert_eq!(output.value(1, 0).unwrap(), Value::Text("a"));
    assert_eq!(output.value(0, 1).unwrap(), Value::Text("Value"));
    assert_eq!(output.value(1, 1).unwrap(), Value::Number(2.0));
}

#[test]
fn conversion_errors_are_values_unless_null_is_asked_for() {
    for (turns_errors_into_null, expected) in
        [(false, Value::Error("conversion")), (true, Value::Null)]
    {
        let output = query(
            r#"[{"Key":"bad","Value":1}]"#,
            &change_type("key", "number", turns_errors_into_null),
        );

        assert_eq!(output.value(0, 0).unwrap(), expected);
    }
}

#[test]
fn conversion_has_no_language_or_time_zone() {
    for (kind, input, expected, text) in [
        ("number", "01.50", Value::Number(1.5), "1.5"),
        ("logical", "true", Value::Logical(true), "true"),
        ("logical", "false", Value::Logical(false), "false"),
        ("date", "1970-01-02", Value::Date(1), "1970-01-02"),
        (
            "dateTime",
            "1969-12-31T23:59:59.999999",
            Value::DateTime(-1),
            "1969-12-31T23:59:59.999999",
        ),
        (
            "dateTime",
            "1970-01-01T00:00:00.000000",
            Value::DateTime(0),
            "1970-01-01T00:00:00",
        ),
    ] {
        let source = format!(r#"[{{"Key":"{input}","Value":1}}]"#);
        let typed = query(&source, &change_type("key", kind, false));

        assert_eq!(typed.value(0, 0).unwrap(), expected);

        let to_text = steps(&change_type("key", "text", false));
        let output = execute(typed, &to_text, &[], &Limits::default()).unwrap();

        assert_eq!(output.value(0, 0).unwrap(), Value::Text(text));
    }
}

#[test]
fn incompatible_json_cells_remain_errors_when_aggregated() {
    let source = json_batch(
        r#"[{"Key":"a","Value":{"nested":1}},{"Key":"a","Value":[1]},{"Key":"a","Value":true}]"#,
        KEY_AND_VALUE,
    );

    for row in 0..3 {
        assert_eq!(source.value(1, row).unwrap(), Value::Error("conversion"));
    }

    let grouped = steps(
        r#"{"group":{"keyColumnIds":["key"],"aggregates":[
            {"id":"rows","name":"Rows","summary":{"rowCount":true}},
            {"id":"sum","name":"Sum","summary":{"sum":"value"}}
        ]}}"#,
    );
    let output = execute(source, &grouped, &[], &Limits::default()).unwrap();

    assert_eq!(output.value(1, 0).unwrap(), Value::Number(3.0));
    assert_eq!(output.value(2, 0).unwrap(), Value::Error("conversion"));
}

#[test]
fn nested_conditions_preserve_null_until_row_selection() {
    let condition = format!(
        r#"{{"filter":{{"not":{{"or":[{},{{"contains":{{"columnId":"key","text":"b"}}}}]}}}}}}"#,
        compare("greater", "2")
    );
    let output = query(
        r#"[{"Key":null,"Value":null},{"Key":"a","Value":1},{"Key":"b","Value":3}]"#,
        &condition,
    );

    assert_eq!(output.row_count(), 1);
    assert_eq!(output.value(0, 0).unwrap(), Value::Text("a"));
}

#[test]
fn invalid_columns_and_output_growth_are_rejected() {
    let source = json_source(&[("key", "Key", "text")]);
    let batch = parse_source(br#"[{"Key":"a"}]"#, &source, &Limits::default()).unwrap();
    let missing = steps(r#"{"select":["missing"]}"#);

    assert_eq!(
        execute(batch, &missing, &[], &Limits::default())
            .unwrap_err()
            .code,
        "column"
    );

    let limits = Limits {
        max_rows: 0,
        ..Limits::default()
    };
    assert_eq!(
        parse_source(br#"[{"Key":"a"}]"#, &source, &limits)
            .unwrap_err()
            .code,
        "limit"
    );
}

#[test]
fn a_run_takes_no_more_steps_than_its_limit() {
    let batch = json_batch(r#"[{"Key":"a","Value":1}]"#, KEY_AND_VALUE);
    let two = steps(r#"{"select":["key"]},{"select":["key"]}"#);
    let limits = Limits {
        max_steps: 1,
        ..Limits::default()
    };

    assert_eq!(
        execute(batch, &two, &[], &limits).unwrap_err().code,
        "limit"
    );
}

#[test]
fn a_number_too_large_for_a_cell_is_an_error() {
    let source = json_batch(r#"[{"Value":1e309}]"#, &[("value", "Value", "number")]);

    assert_eq!(source.value(0, 0).unwrap(), Value::Error("conversion"));
}
