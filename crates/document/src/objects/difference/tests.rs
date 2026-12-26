use crate::document::Document;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::record::from_json;

fn with(changes: &str) -> Document {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    change(&mut document, from_json(changes).unwrap());
    document
}

fn change(document: &mut Document, changes: ObjectChanges) {
    document.change_as_this_person(changes.into()).unwrap();
}

#[test]
fn the_changes_lead_to_the_version_and_name_only_what_differs() {
    let version = with(
        r#"[{"type":"note","sheetId":"s1","put":{"id":"kept","cell":"A1","text":"same"}},
            {"type":"note","sheetId":"s1","put":{"id":"other","cell":"A2","text":"then"}},
            {"type":"merge","sheetId":"s2","put":{"id":"gone","area":"B2:C3"}}]"#,
    );
    let mut now = with(
        r#"[{"type":"note","sheetId":"s1","put":{"id":"kept","cell":"A1","text":"same"}},
            {"type":"note","sheetId":"s1","put":{"id":"other","cell":"A2","text":"now"}},
            {"type":"note","sheetId":"s2","put":{"id":"new","cell":"D4","text":"later"}}]"#,
    );

    let changes = now.objects().changes_to(version.objects());
    let ids: Vec<_> = changes
        .iter()
        .map(|(key, object)| (key.id.as_str(), object.is_some()))
        .collect();
    assert_eq!(ids, [("other", true), ("new", false), ("gone", true)]);

    change(&mut now, changes);
    assert_eq!(now, version);
    assert!(now.objects().changes_to(version.objects()).is_empty());
}

/// Two lists are read side by side, so an object out of order would go and come again.
#[test]
fn objects_of_every_type_and_sheet_come_in_the_order_of_their_keys() {
    let all = with(
        r#"[{"type":"table","sheetId":"s2","put":{"id":"t","name":"Sales","area":"A1:B3",
             "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}},
            {"type":"note","sheetId":"s2","put":{"id":"b","cell":"A2","text":"b"}},
            {"type":"note","sheetId":"s2","put":{"id":"a","cell":"A9","text":"a"}},
            {"type":"merge","sheetId":"s1","put":{"id":"z","area":"D2:E3"}},
            {"type":"note","sheetId":"s1","put":{"id":"m","cell":"A1","text":"m"}},
            {"type":"merge","sheetId":"s2","put":{"id":"a","area":"D2:E3"}}]"#,
    );
    let objects = all.objects().all();
    let keys: Vec<_> = objects
        .map(|(scope, object)| ObjectKey::of(object, scope))
        .collect();
    assert_eq!(keys.len(), 6);
    assert!(keys.is_sorted(), "{keys:?}");

    let some = with(
        r#"[{"type":"note","sheetId":"s2","put":{"id":"b","cell":"A2","text":"b"}},
            {"type":"merge","sheetId":"s1","put":{"id":"z","area":"D2:E3"}}]"#,
    );
    for (mut now, version) in [(all.clone(), some.clone()), (some, all)] {
        let changes = now.objects().changes_to(version.objects());
        assert_eq!(changes.iter().count(), 4);
        change(&mut now, changes);
        assert_eq!(now, version);
    }
}

/// One after the other, the table and the merge would refuse each other.
#[test]
fn a_table_takes_the_cells_of_a_merge_back() {
    let version = with(
        r#"[{"type":"table","sheetId":"s1","put":{"id":"t","name":"Sales","area":"A1:B3",
             "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}}]"#,
    );
    let mut now = with(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m","area":"A1:B2"}}]"#);

    let changes = now.objects().changes_to(version.objects());
    change(&mut now, changes);

    assert_eq!(now, version);
}
