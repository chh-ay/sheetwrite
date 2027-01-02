use super::*;
use crate::document::Document;
use crate::record::{to_json, OnDemandCode};

const STORED_TABLE: &str = r#"{"type":"storedTable","object":{"id":"facts","name":"Facts","rowCount":0,"columns":[{"id":"Day","name":"Day","type":"text"}],"excelTableId":"Facts_1"}}"#;

/// A head with a table `t1` on its sheet, and these objects of the workbook.
fn head(objects: &[String]) -> DocumentHead {
    let text = format!(
        r#"{{"version":1,"sheets":[{{"sheetId":"s1","name":"Data","objects":[{{"type":"table","object":{{"id":"t1","name":"Orders","area":"A1:A4","columns":[{{"id":"c0","name":"Day"}}]}}}}]}}],"objects":[{}]}}"#,
        objects.join(",")
    );
    DocumentHead::from_json(&text, OnDemandCode::Loaded).unwrap_or_else(|problem| {
        panic!("{}: {text}", problem.message);
    })
}

fn query(id: &str, joins: &[&str]) -> String {
    let steps: Vec<_> = (1..)
        .zip(joins)
        .map(|(order, joined)| {
            format!(
                r#"{{"id":"{order}","order":{order},"step":{{"join":{{"queryId":"{joined}","kind":"inner","keys":[]}}}}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"type":"savedQuery","object":{{"id":"{id}","name":"Query {id}","source":{{"host":{{"sourceId":"s","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[{}]}}}}"#,
        steps.join(",")
    )
}

fn pivot(id: &str, source: &str) -> String {
    format!(
        r#"{{"type":"pivot","object":{{"id":"{id}","name":"Pivot {id}","source":{source},"startCell":{{"sheetId":"s1","cell":"H2"}},"fields":[],"rows":[],"columns":[],"values":[]}}}}"#
    )
}

fn ids(head: &DocumentHead) -> Vec<&str> {
    let objects = head.objects.0.iter();
    objects.map(|StatedObject(own)| own.id().as_str()).collect()
}

fn opens(mut head: DocumentHead) -> bool {
    let changes = head.take_changes();
    Document::default().change_as_this_person(changes).is_ok()
}

/// b joins one that is gone, c joins b, and d joins c and one that is there.
#[test]
fn a_query_goes_with_the_one_that_it_joins_and_the_others_stay() {
    let objects = [
        query("d", &["c", "a"]),
        query("c", &["b"]),
        query("a", &[]),
        query("b", &["a", "gone"]),
        query("e", &["a"]),
    ];
    let mut saved = head(&objects);
    assert!(!opens(saved.clone()), "an edit would be refused");

    let problems = saved.leave_out_without_target();

    assert_eq!(ids(&saved), ["a", "e"]);
    let said: Vec<_> = problems.iter().map(|own| own.message.as_str()).collect();
    assert_eq!(
        said,
        ["d", "c", "b"].map(|id| format!(
            "The query \"Query {id}\" was left out, because one that it joins is gone."
        ))
    );
    assert!(problems
        .iter()
        .all(|own| own.code == ProblemCode::ObjectLeftOut));
    assert!(opens(saved));
}

#[test]
fn a_pivot_stays_as_it_is_when_its_table_is_gone() {
    let objects = [
        pivot("lost", r#"{"tableId":"gone"}"#),
        pivot("lost-model", r#"{"modelTableId":"gone"}"#),
        pivot("table", r#"{"tableId":"t1"}"#),
        pivot("model", r#"{"modelTableId":"t1"}"#),
        pivot("stored", r#"{"modelTableId":"facts"}"#),
        // Only the data model reads stored tables.
        pivot("not-in-cells", r#"{"tableId":"facts"}"#),
        pivot("cells", r#"{"cells":{"sheetId":"s1","area":"A1:A4"}}"#),
        STORED_TABLE.to_owned(),
    ];
    let mut saved = head(&objects);
    let before = to_json(&saved);

    let problems = saved.leave_out_without_target();

    assert_eq!(to_json(&saved), before);
    let said: Vec<_> = problems
        .iter()
        .map(|own| (own.code, own.message.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            "The pivot \"Pivot lost\" has lost its source table.",
            "The pivot \"Pivot lost-model\" has lost its source table.",
            "The pivot \"Pivot not-in-cells\" has lost its source table.",
        ]
        .map(|message| (ProblemCode::PivotSourceGone, message))
    );
    let json = to_json(&problems[0]);
    assert!(json.contains("Data!H2"), "{json}");
    assert!(opens(saved));
}

/// As when the sheet is removed, but each gets a problem. An edit that makes the first one or the
/// query is refused.
#[test]
fn an_object_loses_only_what_it_had_on_a_missing_sheet() {
    let output = r#","output":{"tableId":"t9","tableName":"T","startCell":{"sheetId":"gone","cell":"A1"}}}}"#;
    let with_output = query("q", &[]).replace("\"steps\":[]}}", &format!("\"steps\":[]{output}"));
    let pivot_there = pivot("there", r#"{"tableId":"t1"}"#).replace(
        r#""startCell":{"sheetId":"s1""#,
        r#""startCell":{"sheetId":"gone""#,
    );
    let reads_it = pivot("reads", r#"{"cells":{"sheetId":"gone","area":"A1:B4"}}"#);
    let name = r#"{"type":"name","object":{"id":"n","name":"Rate","target":{"cells":{"sheetId":"gone","area":"A1"}}}}"#;
    let mut saved = head(&[pivot_there, with_output, reads_it, name.to_owned()]);
    assert!(!opens(saved.clone()), "an edit would be refused");

    let problems = saved.leave_out_without_target();

    assert_eq!(ids(&saved), ["q", "reads", "n"]);
    let json = to_json(&saved);
    assert!(!json.contains("gone"), "{json}");
    let said: Vec<_> = problems
        .iter()
        .map(|own| (own.code, own.message.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (
                ProblemCode::ObjectLeftOut,
                "The pivot \"Pivot there\" was left out, because its sheet is gone.",
            ),
            (
                ProblemCode::ObjectLostSheet,
                "The query \"Query q\" has no place for its result, because that sheet is gone.",
            ),
            (
                ProblemCode::PivotSourceGone,
                "The pivot \"Pivot reads\" has lost its source, because that sheet is gone.",
            ),
            (
                ProblemCode::ObjectLostSheet,
                "The name \"Rate\" has lost what it read on a sheet that is gone.",
            ),
        ]
    );
    let object = problems[1].object.as_ref().unwrap();
    assert_eq!(
        (
            object.object_type,
            object.id.as_str(),
            object.name.as_deref()
        ),
        (ObjectType::SavedQuery, "q", Some("Query q"))
    );
    assert!(opens(saved));
}

#[test]
fn a_whole_document_has_no_problem() {
    let mut saved = head(&[
        query("a", &["b"]),
        query("b", &[]),
        pivot("p", r#"{"tableId":"t1"}"#),
    ]);

    assert_eq!(saved.leave_out_without_target(), []);
    assert_eq!(ids(&saved), ["a", "b", "p"]);
}
