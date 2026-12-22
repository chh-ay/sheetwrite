use super::{PublicLocator, QueryCondition, QueryConditions, QuerySource, QuerySteps, SavedQuery};
use crate::column_id::ColumnId;
use crate::record::{from_json, to_json, RecordError};
use crate::saved_query::QueryStep;

const COLUMNS: &str = r#"[{"id":"a","name":"A","type":"number"}]"#;

fn query(source: &str, steps: &str) -> String {
    format!(r#"{{"id":"q1","name":"Sales","source":{source},"steps":[{steps}]}}"#)
}

fn host() -> String {
    format!(r#"{{"host":{{"sourceId":"s","columns":{COLUMNS}}}}}"#)
}

fn refused_field(json: &str) -> &'static str {
    match from_json::<SavedQuery>(json) {
        Err(RecordError::InvalidField(field)) => field,
        other => panic!("{other:?}: {json}"),
    }
}

#[test]
fn each_source_and_step_is_written_as_it_was_read() {
    let csv = format!(
        r#"{{"csv":{{"sourceId":"s","locator":"https://example.com/a.csv","columns":{COLUMNS},"delimiter":";","hasNoHeaderRow":true,"keepsEmptyText":true}}}}"#
    );
    let json =
        format!(r#"{{"json":{{"sourceId":"s","columns":{COLUMNS},"path":["data","items"]}}}}"#);
    for source in [csv, json, host()] {
        let text = query(&source, "");
        assert_eq!(to_json(&from_json::<SavedQuery>(&text).unwrap()), text);
    }

    for step in [
        r#"{"select":["b","a"]}"#,
        r#"{"rename":[{"columnId":"a","name":"B"}]}"#,
        r#"{"changeType":{"columnId":"a","type":"dateTime"}}"#,
        r#"{"changeType":{"columnId":"a","type":"text","turnsErrorsIntoNull":true}}"#,
        r#"{"join":{"queryId":"q2","kind":"leftAnti","keys":[{"leftColumnId":"a","rightColumnId":"b"}]}}"#,
        r#"{"group":{"keyColumnIds":["a"],"aggregates":[{"id":"n","name":"N","summary":{"rowCount":true}},{"id":"m","name":"M","summary":{"max":"a"}}]}}"#,
        r#"{"unpivot":{"columnIds":["a"],"nameColumn":{"id":"n","name":"N"},"valueColumn":{"id":"v","name":"V"}}}"#,
        r#"{"filter":{"not":{"or":[{"isNull":"a"},{"isTrue":"a"},{"contains":{"columnId":"a","text":""}}]}}}"#,
        r#"{"filter":{"and":[]}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"lessOrEqual","value":-0.1}}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"equal","value":null}}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"notEqual","value":"x"}}}"#,
        r#"{"filter":{"compare":{"columnId":"a","operator":"greater","value":false}}}"#,
    ] {
        let text = query(&host(), step);
        let read: SavedQuery = from_json(&text).unwrap_or_else(|error| panic!("{error:?}: {text}"));
        assert_eq!(to_json(&read), text);
    }

    let output = r#","output":{"tableId":"t1","tableName":"Sales","startCell":{"sheetId":"s1","cell":{"rowIndex":3,"columnIndex":2}}}}"#;
    let with_output = query(&host(), "").replace("[]}", &format!("[]{output}"));
    let read: SavedQuery = from_json(&with_output).unwrap();
    assert_eq!(to_json(&read), with_output);
}

#[test]
fn a_usual_value_is_left_out() {
    let source = format!(
        r#"{{"csv":{{"sourceId":"s","columns":{COLUMNS},"delimiter":",","hasNoHeaderRow":false}}}}"#
    );
    let read: SavedQuery = from_json(&query(&source, "")).unwrap();

    let short = format!(r#"{{"csv":{{"sourceId":"s","columns":{COLUMNS}}}}}"#);
    assert_eq!(to_json(&read), query(&short, ""));
}

#[test]
fn a_value_no_query_can_have_is_refused() {
    for step in [
        "{}",
        r#"{"select":null}"#,
        r#"{"select":["a"],"filter":{"isNull":"a"}}"#,
    ] {
        assert_eq!(refused_field(&query(&host(), step)), "steps", "{step}");
    }

    for (step, field) in [
        (r#"{"select":[""]}"#, "select"),
        (
            r#"{"filter":{"compare":{"columnId":"a","operator":"equal","value":1e999}}}"#,
            "value",
        ),
        (
            r#"{"filter":{"compare":{"columnId":"a","operator":"equal","value":[]}}}"#,
            "value",
        ),
        (
            r#"{"group":{"keyColumnIds":[],"aggregates":[{"id":"n","name":"N","summary":{"rowCount":false}}]}}"#,
            "rowCount",
        ),
    ] {
        assert_eq!(refused_field(&query(&host(), step)), field, "{step}");
    }

    for delimiter in ["", ";;", "é", "\\n", "\\\"", "\\u0000"] {
        let source = format!(
            r#"{{"csv":{{"sourceId":"s","columns":{COLUMNS},"delimiter":"{delimiter}"}}}}"#
        );
        assert_eq!(refused_field(&query(&source, "")), "delimiter", "{source}");
    }

    let no_columns = r#"{"host":{"sourceId":"s","columns":[]}}"#;
    assert!(from_json::<QuerySource>(no_columns).is_err());
    let too_many = vec![r#"{"select":["a"]}"#; 257].join(",");
    assert_eq!(refused_field(&query(&host(), &too_many)), "steps");
}

#[test]
fn a_condition_that_can_be_saved_can_be_read() {
    let nested = |depth: usize| {
        let innermost = QueryCondition::IsTrue(ColumnId::new("a").unwrap());
        let condition = (1..depth).fold(innermost, |inner, _| {
            QueryCondition::And(QueryConditions::new(vec![inner]).unwrap())
        });
        QuerySteps::new(vec![QueryStep::Filter(condition)])
    };

    let deepest = to_json(&nested(48).unwrap());
    // A whole document puts the query about ten levels deep.
    let in_document = format!("{}{deepest}{}", "[".repeat(16), "]".repeat(16));
    assert!(from_json::<QuerySteps>(&deepest).is_ok());
    assert_ne!(
        from_json::<QuerySteps>(&in_document).err(),
        Some(RecordError::NotJson)
    );
    assert_eq!(nested(49), None);
}

#[test]
fn a_locator_names_no_user() {
    for refused in [
        "https://user:pw@example.com/a.csv",
        "https://user@example.com",
        " HTTPS:\\\\user:pw@example.com",
        "http:user:pw@example.com",
        "ht\ntps://user:p\tw@example.com",
        "sftp://user:pw@example.com/a.csv",
        "",
    ] {
        assert_eq!(PublicLocator::new(refused), None, "{refused}");
    }

    for allowed in [
        "https://example.com/a@b.csv?mail=c@d#e@f",
        "C:\\data\\a@b.csv",
        "mailto:user@example.com",
        "reports/a@b.csv",
        "sales",
    ] {
        assert!(PublicLocator::new(allowed).is_some(), "{allowed}");
    }
}
