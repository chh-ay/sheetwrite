use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChange;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object_type::ObjectType;
use crate::document::on_demand_object::OnDemandObject;
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::record::from_json;
use crate::sheet::tabs::TabChange;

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
        object: OnDemandObject::SavedQuery(from_json(&json).unwrap()).into(),
    }
}

fn query(id: &str, joins: &[&str]) -> ObjectChange {
    query_with(id, id, joins, "")
}

fn query_into(id: &str, table: &str) -> ObjectChange {
    let output = format!(
        r#","output":{{"tableId":"{table}","tableName":"T","startCell":{{"sheetId":"s1","cell":"A1"}}}}"#
    );
    query_with(id, id, &[], &output)
}

#[test]
fn a_query_keeps_no_place_on_a_removed_sheet() {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    assert_eq!(document.refusal_of(vec![query_into("a", "t1")]), None);

    let before = document.clone();
    let undo = document
        .change_as_this_person(DocumentChanges {
            tabs: vec![TabChange::Remove {
                sheet_id: SheetId::new("s1").unwrap(),
            }],
            ..DocumentChanges::default()
        })
        .unwrap();
    let has_output = |document: &Document| {
        document.objects().all().any(
            |(_, object)| matches!(object.on_demand(), Some(OnDemandObject::SavedQuery(query)) if query.output.is_some()),
        )
    };
    assert!(has_output(&before) && !has_output(&document));

    document.change_as_this_person(undo).unwrap();
    assert_eq!(document, before);
}

#[test]
fn queries_that_join_each_other_can_come_in_any_order() {
    for changes in [
        vec![query("a", &["b"]), query("b", &["c"]), query("c", &[])],
        vec![query("c", &[]), query("b", &["c"]), query("a", &["b"])],
    ] {
        assert_eq!(Document::with_sheets(&["s1"]).refusal_of(changes), None);
    }
}

#[test]
fn a_query_that_another_one_joins_cannot_be_removed() {
    let mut document = Document::with_sheets(&["s1"]);
    document.refusal_of(vec![query("a", &["b"]), query("b", &[])]);

    let refusal = document.refusal_of(vec![ObjectChange::Remove(key("b"))]);
    let expected = ObjectRefusal::JoinsMissingQuery {
        query: key("a"),
        missing_id: ObjectId::new("b").unwrap(),
    };
    assert_eq!(refusal, Some(expected));

    let both = vec![
        ObjectChange::Remove(key("a")),
        ObjectChange::Remove(key("b")),
    ];
    assert_eq!(document.refusal_of(both), None);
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
    let refusal = Document::with_sheets(&["s1"]).refusal_of(cycle);
    assert_eq!(refusal, Some(ObjectRefusal::JoinsItself(key("b"))));

    let itself = Document::with_sheets(&["s1"]).refusal_of(vec![query("a", &["a"])]);
    assert_eq!(itself, Some(ObjectRefusal::JoinsItself(key("a"))));
}

#[test]
fn a_name_and_an_output_table_belong_to_one_query() {
    let mut document = Document::with_sheets(&["s1"]);
    document.refusal_of(vec![
        query_with("a", "Größe", &[], ""),
        query_into("b", "t1"),
    ]);

    let same_name = document.refusal_of(vec![query_with("c", "GRÖSSE", &[], "")]);
    assert_eq!(same_name, None);
    let same_name = document.refusal_of(vec![query_with("d", "GRÖßE", &[], "")]);
    assert_eq!(same_name, Some(ObjectRefusal::NameTaken(key("a"))));

    let same_table = document.refusal_of(vec![query_into("e", "t1")]);
    assert_eq!(same_table, Some(ObjectRefusal::OutputTableTaken(key("b"))));
}

#[test]
fn a_query_does_not_load_to_a_missing_sheet() {
    let mut document = Document::with_sheets(&["s2"]);
    let to_missing_sheet = ObjectChanges::new(vec![query_into("a", "t1")]).unwrap();

    let refusal = DocumentRefusal::NoSuchSheet(SheetId::new("s1").unwrap());
    let before = document.clone();
    assert_eq!(
        document.change_as_this_person(to_missing_sheet.into()),
        Err(refusal)
    );
    assert_eq!(document, before);

    assert_eq!(document.refusal_of(vec![query("a", &[])]), None);
}

/// The rules look at the workbook only.
#[test]
fn a_query_can_not_be_put_on_a_sheet() {
    let sheet = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let ObjectChange::Put { object, .. } = query("a", &["a"]) else {
        panic!("not a put");
    };

    let on_sheet = ObjectChange::Put {
        scope: sheet,
        object,
    };
    assert_eq!(ObjectChanges::new(vec![on_sheet]), None);
}
