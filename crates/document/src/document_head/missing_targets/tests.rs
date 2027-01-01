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
    let steps: Vec<_> = joins
        .iter()
        .map(|joined| format!(r#"{{"join":{{"queryId":"{joined}","kind":"inner","keys":[]}}}}"#))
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
            "The source table of the pivot \"Pivot lost\" is gone.",
            "The source table of the pivot \"Pivot lost-model\" is gone.",
            "The source table of the pivot \"Pivot not-in-cells\" is gone.",
        ]
        .map(|message| (ProblemCode::PivotSourceGone, message))
    );
    let json = to_json(&problems[0]);
    assert!(json.contains("Data!H2"), "{json}");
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
