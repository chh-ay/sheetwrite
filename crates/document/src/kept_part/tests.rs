use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{
    SealedLink, SealedLinks, SealedPart, SealedParts, SealedPiece, SealedTarget, LINK_COUNT_MAX,
    PART_COUNT_MAX,
};
use crate::contents::ContentId;
use crate::document::{Document, DocumentRefusal};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::record::{from_json, to_json};
use crate::short_text::ShortText;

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
fn a_saved_file_needs_all_parts_that_link_to_each_other() {
    let mut document = with_bytes();
    let change = cache("", "workbook", "records1.xml");
    let remove = document.change_as_this_person(put(&change).into()).unwrap();

    let both = BTreeSet::from([CACHE, RECORDS].map(ContentId::of));
    assert_eq!(document.named_contents(), both);

    let put_back = document.change_as_this_person(remove).unwrap();
    assert_eq!(to_json(&put_back.objects), change);
    assert!(document.named_contents().is_empty());

    // Somebody saved meanwhile, and the undo still finds the bytes.
    document.change_as_this_person(put_back).unwrap();
    assert_eq!(document.named_contents(), both);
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

    let has_its_name_twice = whole.replace("records1.xml", "cache1.xml");
    let leads_nowhere = cache("", "workbook", "records2.xml");
    let on_another_owner = cache("", "sheet", "records1.xml");
    let not_on_its_sheet = cache(r#""sheetId":"s1","#, "file", "records1.xml");
    for change in [
        has_its_name_twice,
        leads_nowhere,
        on_another_owner,
        not_on_its_sheet,
    ] {
        let refusal = refusal_of(with_bytes(), &change);
        assert!(
            matches!(refusal, ObjectRefusal::KeptPartIsDamaged(_)),
            "{change}"
        );
    }
}

#[test]
fn the_largest_piece_is_checked_quickly() {
    let text = |text: String| ShortText::new(&text).unwrap();
    let last = SealedTarget::Part(text(format!("part{}", PART_COUNT_MAX - 1)));
    let links: Vec<_> = (0..LINK_COUNT_MAX)
        .map(|link| SealedLink {
            id: text(format!("rId{link}")),
            kind: text("image".to_owned()),
            target: last.clone(),
        })
        .collect();
    let part = |number| SealedPart {
        name: text(format!("part{number}")),
        content_type: text("image/png".to_owned()),
        content: ContentId::of(b""),
        links: SealedLinks::new(links.clone()).unwrap(),
    };
    let piece = SealedPiece {
        content: ContentId::of(b""),
        links: SealedLinks::new(Vec::new()).unwrap(),
        parts: SealedParts::new((0..PART_COUNT_MAX).map(part).collect()).unwrap(),
    };

    let start = Instant::now();
    assert!(piece.is_whole(None));
    assert!(start.elapsed() < Duration::from_secs(2));
}
