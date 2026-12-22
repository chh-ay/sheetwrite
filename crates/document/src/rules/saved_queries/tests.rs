use crate::document::Document;
use crate::object::change::ObjectKey;
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::id::{ObjectId, ObjectScope};
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::record::from_json;

fn key(id: &str) -> ObjectKey {
    ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::SavedQuery,
        id: ObjectId::new(id).unwrap(),
    }
}

fn query_with(id: &str, name: &str, joins: &[&str], output: &str) -> ObjectChange {
    let steps: Vec<String> = joins
        .iter()
        .map(|joined| format!(r#"{{"join":{{"queryId":"{joined}","kind":"inner","keys":[]}}}}"#))
        .collect();
    let json = format!(
        r#"{{"id":"{id}","name":"{name}","source":{{"host":{{"sourceId":"s","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[{}]{output}}}"#,
        steps.join(",")
    );

    ObjectChange::Put {
        scope: ObjectScope::Workbook,
        object: DocumentObject::SavedQuery(from_json(&json).unwrap()),
    }
}

fn query(id: &str, joins: &[&str]) -> ObjectChange {
    query_with(id, id, joins, "")
}

fn query_into(id: &str, table: &str) -> ObjectChange {
    let output = format!(
        r#","output":{{"tableId":"{table}","tableName":"T","startCell":{{"sheetId":"s1","cell":{{"rowIndex":0,"columnIndex":0}}}}}}"#
    );
    query_with(id, id, &[], &output)
}

fn change(document: &mut Document, changes: Vec<ObjectChange>) -> Option<ObjectRefusal> {
    document.change(ObjectChanges::new(changes).unwrap()).err()
}

#[test]
fn queries_that_join_each_other_can_come_in_any_order() {
    for changes in [
        vec![query("a", &["b"]), query("b", &["c"]), query("c", &[])],
        vec![query("c", &[]), query("b", &["c"]), query("a", &["b"])],
    ] {
        assert_eq!(change(&mut Document::default(), changes), None);
    }
}

#[test]
fn a_query_that_another_one_joins_cannot_be_removed() {
    let mut document = Document::default();
    change(&mut document, vec![query("a", &["b"]), query("b", &[])]);

    let refusal = change(&mut document, vec![ObjectChange::Remove(key("b"))]);
    let expected = ObjectRefusal::JoinsMissingQuery {
        query: key("a"),
        missing_id: ObjectId::new("b").unwrap(),
    };
    assert_eq!(refusal, Some(expected));

    let both = vec![
        ObjectChange::Remove(key("a")),
        ObjectChange::Remove(key("b")),
    ];
    assert_eq!(change(&mut document, both), None);
}

#[test]
fn a_refused_cycle_names_a_query_in_it() {
    // `a` only reads the cycle of `b` and `c`.
    let cycle = vec![
        query("a", &["b"]),
        query("b", &["c"]),
        query("c", &["b"]),
        query("d", &[]),
    ];
    let refusal = change(&mut Document::default(), cycle);
    assert_eq!(refusal, Some(ObjectRefusal::JoinsItself(key("b"))));

    let itself = change(&mut Document::default(), vec![query("a", &["a"])]);
    assert_eq!(itself, Some(ObjectRefusal::JoinsItself(key("a"))));
}

#[test]
fn a_name_and_an_output_table_belong_to_one_query() {
    let mut document = Document::default();
    change(
        &mut document,
        vec![query_with("a", "Größe", &[], ""), query_into("b", "t1")],
    );

    let same_name = change(&mut document, vec![query_with("c", "GRÖSSE", &[], "")]);
    assert_eq!(same_name, None);
    let same_name = change(&mut document, vec![query_with("d", "GRÖßE", &[], "")]);
    assert_eq!(same_name, Some(ObjectRefusal::NameTaken(key("a"))));

    let same_table = change(&mut document, vec![query_into("e", "t1")]);
    assert_eq!(same_table, Some(ObjectRefusal::OutputTableTaken(key("b"))));
}
