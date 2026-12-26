use std::rc::Rc;

use crate::contents::ContentId;
use crate::document::{Document, DocumentRefusal};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::record::{from_json, to_json};

const CACHE: &[u8] = b"<pivotCacheDefinition/>";
const RECORDS: &[u8] = b"<pivotCacheRecords/>";

fn text_of(bytes: &[u8]) -> String {
    ContentId::of(bytes).to_text()
}

/// A cache whose records link back to it. `linked` is the part that it names.
fn cache(sheet: &str, owner: &str, linked: &str) -> String {
    let link = |id: &str, part: &str| {
        format!(r#"{{"id":"{id}","kind":"cache","target":{{"part":"{part}"}}}}"#)
    };
    let records = format!(
        r#"{{"name":"records1.xml","contentType":"application/xml","content":"{}","links":[{}]}}"#,
        text_of(RECORDS),
        link("rId1", "cache1.xml"),
    );
    let piece = format!(
        r#"{{"content":"{}","links":[{}],"parts":[{records}]}}"#,
        text_of(CACHE),
        link("rId7", linked),
    );
    let part = format!(
        r#"{{"id":"k1","place":{{"owner":"{owner}"}},"kind":"pivotCacheDefinition","name":"cache1.xml","contentType":"application/xml","piece":{piece},"cacheNumber":99}}"#
    );

    format!(r#"[{{"type":"keptPart",{sheet}"put":{part}}}]"#)
}

fn put(json: &str) -> ObjectChanges {
    from_json(json).unwrap()
}

fn with_bytes() -> Document {
    let mut document = Document::with_sheets(&["s1"]);
    for bytes in [CACHE, RECORDS] {
        document.add_content(Rc::from(bytes)).unwrap();
    }

    document
}

#[test]
fn parts_that_link_to_each_other_keep_all_their_bytes() {
    let mut document = with_bytes();
    let change = cache("", "workbook", "records1.xml");
    let remove = document.change_as_this_person(put(&change).into()).unwrap();

    document.drop_unused_contents(|_| false);
    for bytes in [CACHE, RECORDS] {
        let held = document.contents().get(ContentId::of(bytes));
        assert_eq!(held.map(AsRef::as_ref), Some(bytes));
    }

    let put_back = document.change_as_this_person(remove).unwrap();
    assert_eq!(to_json(&put_back.objects), change);

    document.drop_unused_contents(|_| false);
    assert_eq!(document.contents().iter().count(), 0);
}

#[test]
fn a_part_that_a_saved_file_would_break_on_is_refused() {
    let refusal_of = |mut document: Document, change: &str| {
        let refused = document.change_as_this_person(put(change).into());
        let Err(DocumentRefusal::Object(refusal)) = refused else {
            panic!("{refused:?}");
        };
        refusal
    };

    let whole = cache("", "workbook", "records1.xml");
    let without_bytes = refusal_of(Document::with_sheets(&["s1"]), &whole);
    assert!(matches!(without_bytes, ObjectRefusal::ContentNotFound(_)));

    let leads_nowhere = cache("", "workbook", "records2.xml");
    let on_another_owner = cache("", "sheet", "records1.xml");
    let not_on_its_sheet = cache(r#""sheetId":"s1","#, "file", "records1.xml");
    for change in [leads_nowhere, on_another_owner, not_on_its_sheet] {
        let refusal = refusal_of(with_bytes(), &change);
        assert!(
            matches!(refusal, ObjectRefusal::KeptPartIsDamaged(_)),
            "{change}"
        );
    }
}
