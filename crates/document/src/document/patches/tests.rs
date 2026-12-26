use sheetwrite_base::{Area, Axis, LineShift, Lines, Shift};

use crate::change::passed_edits::PassedEdit;
use crate::change::Change;
use crate::document::tests::{on_sheet, pivot};
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::pivot::Pivot;
use crate::record::{from_json, to_json};
use crate::sheet_area::SheetArea;
use crate::sheet_cell::SheetCell;

const NOTE: (&str, &str) = ("note", r#"{"id":"o","cell":"B3","text":"Old"}"#);
const LINK: (&str, &str) = (
    "link",
    r#"{"id":"o","areas":["B3"],"target":{"web":"https://example.com/"}}"#,
);
const RULE: (&str, &str) = (
    "validationRule",
    r#"{"id":"o","areas":["B3:B5"],"condition":{"formula":"=$A3>1"},"alert":{"style":"stop"}}"#,
);
const FORMAT: (&str, &str) = (
    "conditionalFormat",
    r#"{"id":"o","areas":["B3:B5"],"priority":1,"condition":{"formula":"=$A3>1"},"style":{}}"#,
);

fn object((object_type, json): (&str, &str)) -> DocumentObject {
    let change = format!(r#"{{"type":"{object_type}","sheetId":"s1","put":{json}}}"#);
    match from_json(&change).unwrap() {
        ObjectChange::Put { object, .. } => object,
        ObjectChange::Remove(key) => panic!("nothing is removed: {key:?}"),
    }
}

fn with(object: &DocumentObject) -> Document {
    let mut document = Document::with_sheets(&["s1"]);
    let put = ObjectChange::Put {
        scope: on_sheet("s1"),
        object: object.clone(),
    };
    let changes = ObjectChanges::new(vec![put]).unwrap();
    document.change_as_this_person(changes.into()).unwrap();
    document
}

fn now(document: &Document, like: &DocumentObject) -> Option<DocumentObject> {
    let key = ObjectKey::of(like, &on_sheet("s1"));
    document.objects().object(&key).cloned()
}

fn patch(object: &DocumentObject, fields: &str) -> DocumentChanges {
    DocumentChanges {
        patches: vec![ObjectPatch::read(on_sheet("s1"), object, fields).unwrap()],
        ..DocumentChanges::default()
    }
}

/// Both people have changed the same object, without knowing of each other.
#[test]
fn a_patch_and_its_undo_leave_the_fields_of_somebody_else_alone() {
    for (kind, mine, theirs, both, after_my_undo) in [
        (
            NOTE,
            r#"{"text":"Mine"}"#,
            r#"{"shown":true}"#,
            r#"{"id":"o","cell":"B3","text":"Mine","shown":true}"#,
            r#"{"id":"o","cell":"B3","text":"Old","shown":true}"#,
        ),
        (
            LINK,
            r#"{"label":"Mine"}"#,
            r#"{"areas":["C4"]}"#,
            r#"{"id":"o","areas":["C4"],"target":{"web":"https://example.com/"},"label":"Mine"}"#,
            r#"{"id":"o","areas":["C4"],"target":{"web":"https://example.com/"}}"#,
        ),
        // The formula is written for the first cell, so the later change wins with both.
        (
            RULE,
            r#"{"condition":{"formula":"=$A3>9"}}"#,
            r#"{"areas":["B1:B2"]}"#,
            r#"{"id":"o","areas":["B1:B2"],"condition":{"formula":"=$A3>1"},"alert":{"style":"stop"}}"#,
            r#"{"id":"o","areas":["B3:B5"],"condition":{"formula":"=$A3>1"},"alert":{"style":"stop"}}"#,
        ),
        (
            FORMAT,
            r#"{"areas":["B1:B2"]}"#,
            r#"{"priority":7}"#,
            r#"{"id":"o","areas":["B1:B2"],"priority":7,"condition":{"formula":"=$A3>1"},"style":{}}"#,
            r#"{"id":"o","areas":["B3:B5"],"priority":7,"condition":{"formula":"=$A3>1"},"style":{}}"#,
        ),
    ] {
        let before = object(kind);
        let mut document = with(&before);

        let undo = document
            .change_as_this_person(patch(&before, mine))
            .unwrap();
        document
            .change_made_by(patch(&before, theirs), MadeBy::Peer)
            .unwrap();
        assert_eq!(now(&document, &before), Some(object((kind.0, both))));

        document.change_made_by(undo, MadeBy::Undo).unwrap();
        assert_eq!(
            now(&document, &before),
            Some(object((kind.0, after_my_undo)))
        );
    }
}

#[test]
fn an_undo_brings_back_cells_where_they_are_after_rows_came_in_above() {
    for (kind, fields, expected) in [
        (
            NOTE,
            r#"{"cell":"D9"}"#,
            r#"{"id":"o","cell":"B5","text":"Old"}"#,
        ),
        (
            LINK,
            r#"{"areas":["D9"]}"#,
            r#"{"id":"o","areas":["B5"],"target":{"web":"https://example.com/"}}"#,
        ),
        (
            RULE,
            r#"{"areas":["D9"]}"#,
            r#"{"id":"o","areas":["B5:B7"],"condition":{"formula":"=$A5>1"},"alert":{"style":"stop"}}"#,
        ),
    ] {
        let before = object(kind);
        let mut document = with(&before);
        let undo = document
            .change_as_this_person(patch(&before, fields))
            .unwrap();

        let sheet = SheetId::new("s1").unwrap();
        let inserted = LineShift::Insert(Lines::new(Axis::Row, 0, 2).unwrap());
        let shift = Shift::Lines(inserted);
        let moved = MovedCells::on_sheet(&sheet, shift).made_by(MadeBy::Peer);
        document
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();

        let theirs = Change::Shift {
            sheet: sheet.clone(),
            shift,
        };
        let waiting = [Change::Document(undo)];
        let passed = PassedEdit::new(&waiting, vec![theirs], &A1Text).unwrap();
        for change in passed.left {
            let Change::Document(changes) = change else {
                panic!("an undo of an object stays one: {change:?}");
            };
            document.change_made_by(changes, MadeBy::Undo).unwrap();
        }
        assert_eq!(now(&document, &before), Some(object((kind.0, expected))));
    }
}

/// Over the columns A to C of the sheet `s1`, whose fields are `A`, `B` and `C`.
fn with_a_pivot(values: &str) -> (Document, DocumentObject) {
    let sheet_id = SheetId::new("s1").unwrap();
    let cell = |a1: &str| from_json(&format!(r#""{a1}""#)).unwrap();
    let source = SheetArea {
        sheet_id: sheet_id.clone(),
        area: Area::new(cell("A1"), cell("C9")),
    };
    let start = SheetCell {
        sheet_id,
        cell: cell("F1"),
    };
    let without_values = pivot("p", &source, &start);
    let object = without_values.read_onto(values).unwrap().record;

    let mut document = Document::with_sheets(&["s1"]);
    let put = ObjectChange::Put {
        scope: ObjectScope::Workbook,
        object: object.clone(),
    };
    let changes = ObjectChanges::new(vec![put]).unwrap();
    document.change_as_this_person(changes.into()).unwrap();
    (document, object)
}

fn pivot_patch(object: &DocumentObject, fields: &str) -> DocumentChanges {
    DocumentChanges {
        patches: vec![ObjectPatch::read(ObjectScope::Workbook, object, fields).unwrap()],
        ..DocumentChanges::default()
    }
}

fn pivot_now(document: &Document, like: &DocumentObject) -> Pivot {
    let key = ObjectKey::of(like, &ObjectScope::Workbook);
    let object = document.objects().object(&key).unwrap();
    match object.on_demand() {
        Some(OnDemandObject::Pivot(pivot)) => (**pivot).clone(),
        other => panic!("the pivot is one: {other:?}"),
    }
}

fn value(id: &str, order: u32, caption: &str) -> String {
    format!(
        r#"{{"id":"{id}","order":{order},"source":{{"field":{{"fieldId":"B","aggregation":"sum"}}}},"caption":"{caption}"}}"#
    )
}

fn captions(pivot: &Pivot) -> Vec<&str> {
    let values = pivot.values.as_slice().iter();
    values
        .filter_map(|value| value.caption.as_ref())
        .map(|caption| caption.as_str())
        .collect()
}

#[test]
fn two_people_change_different_entries_of_one_list() {
    let put = |entry: String| format!(r#"{{"put":{entry}}}"#);
    let first = value("v1", 0, "First");
    let start = format!(r#"{{"values":[{}]}}"#, put(first.clone()));

    for (mine, theirs, both, after_my_undo) in [
        (
            put(value("v2", 5, "Mine")),
            put(value("v3", 9, "Theirs")),
            &["First", "Mine", "Theirs"][..],
            &["First", "Theirs"][..],
        ),
        (
            r#"{"remove":"v1"}"#.to_owned(),
            put(value("v3", 9, "Theirs")),
            &["Theirs"],
            &["First", "Theirs"],
        ),
        // It says how the entry was, which changes nothing.
        (
            put(first),
            put(value("v1", 0, "Theirs")),
            &["Theirs"],
            &["Theirs"],
        ),
    ] {
        let (mut document, before) = with_a_pivot(&start);
        let change = |entry: &str| pivot_patch(&before, &format!(r#"{{"values":[{entry}]}}"#));

        document
            .change_made_by(change(&theirs), MadeBy::Peer)
            .unwrap();
        let undo = document.change_as_this_person(change(&mine)).unwrap();
        assert_eq!(captions(&pivot_now(&document, &before)), both);

        document.change_made_by(undo, MadeBy::Undo).unwrap();
        assert_eq!(captions(&pivot_now(&document, &before)), after_my_undo);
    }
}

#[test]
fn an_entry_that_somebody_removed_comes_back_only_by_the_undo_of_that() {
    let first = value("v1", 0, "First");
    let start = format!(r#"{{"values":[{{"put":{first}}}]}}"#);
    let renamed = format!(r#"{{"values":[{{"put":{}}}]}}"#, value("v1", 0, "Mine"));
    let removed = r#"{"values":[{"remove":"v1"}]}"#;
    let nothing: [&str; 0] = [];

    // My change came first, and my undo comes after the removal.
    let (mut document, before) = with_a_pivot(&start);
    let undo_of_mine = document
        .change_as_this_person(pivot_patch(&before, &renamed))
        .unwrap();
    let undo_of_theirs = document
        .change_made_by(pivot_patch(&before, removed), MadeBy::Peer)
        .unwrap();
    document.change_made_by(undo_of_mine, MadeBy::Undo).unwrap();
    assert_eq!(captions(&pivot_now(&document, &before)), nothing);
    document
        .change_made_by(undo_of_theirs, MadeBy::Undo)
        .unwrap();
    assert_eq!(captions(&pivot_now(&document, &before)), ["Mine"]);

    // The removal came first, and my change was made without knowing of it.
    let (mut document, before) = with_a_pivot(&start);
    let undo_of_theirs = document
        .change_made_by(pivot_patch(&before, removed), MadeBy::Peer)
        .unwrap();
    let undo_of_mine = document
        .change_as_this_person(pivot_patch(&before, &renamed))
        .unwrap();
    assert_eq!(captions(&pivot_now(&document, &before)), nothing);
    document.change_made_by(undo_of_mine, MadeBy::Undo).unwrap();
    assert_eq!(captions(&pivot_now(&document, &before)), nothing);
    document
        .change_made_by(undo_of_theirs, MadeBy::Undo)
        .unwrap();
    assert_eq!(captions(&pivot_now(&document, &before)), ["First"]);
}

#[test]
fn the_last_free_entry_of_a_list_goes_to_one_of_two_people() {
    let entries: Vec<_> = (0..255)
        .map(|place| {
            let entry = value(&format!("v{place}"), place, "Value");
            format!(r#"{{"put":{entry}}}"#)
        })
        .collect();
    let (mut document, before) = with_a_pivot(&format!(r#"{{"values":[{}]}}"#, entries.join(",")));
    let one_more = |id: &str| {
        let entry = value(id, 900, id);
        pivot_patch(&before, &format!(r#"{{"values":[{{"put":{entry}}}]}}"#))
    };

    document
        .change_made_by(one_more("theirs"), MadeBy::Peer)
        .unwrap();
    let refusal = document
        .change_as_this_person(one_more("mine"))
        .unwrap_err();

    let key = ObjectKey::of(&before, &ObjectScope::Workbook);
    let expected = DocumentRefusal::Object(ObjectRefusal::TooManyEntries(key));
    assert_eq!(refusal, expected);
    let now = pivot_now(&document, &before);
    assert_eq!(captions(&now).last(), Some(&"theirs"));
}

#[test]
fn an_undo_finds_its_entry_after_the_columns_have_moved() {
    let (mut document, before) = with_a_pivot("{}");
    let named = r#"{"fields":[{"put":{"id":"B","source":{"sheetColumn":{"sheetId":"s1","column":"B"}},"caption":"Mine"}}]}"#;
    let undo = document
        .change_as_this_person(pivot_patch(&before, named))
        .unwrap();

    let sheet = SheetId::new("s1").unwrap();
    let shift = Shift::Lines(LineShift::Insert(Lines::new(Axis::Column, 0, 1).unwrap()));
    let moved = MovedCells::on_sheet(&sheet, shift).made_by(MadeBy::Peer);
    document
        .move_cells(&moved, ObjectChanges::default(), &A1Text)
        .unwrap();
    let theirs = r#"{"fields":[{"put":{"id":"C","source":{"sheetColumn":{"sheetId":"s1","column":"D"}},"caption":"Theirs"}}]}"#;
    let moved_pivot = OnDemandObject::Pivot(Box::new(pivot_now(&document, &before))).into();
    document
        .change_made_by(pivot_patch(&moved_pivot, theirs), MadeBy::Peer)
        .unwrap();

    let waiting = [Change::Document(undo)];
    let passed = PassedEdit::new(&waiting, vec![Change::Shift { sheet, shift }], &A1Text).unwrap();
    for change in passed.left {
        let Change::Document(changes) = change else {
            panic!("an undo of an object stays one: {change:?}");
        };
        document.change_made_by(changes, MadeBy::Undo).unwrap();
    }

    let after = pivot_now(&document, &before);
    let fields: Vec<_> = after.fields.as_slice().iter().map(to_json).collect();
    assert_eq!(
        fields,
        [
            r#"{"id":"A","source":{"sheetColumn":{"sheetId":"s1","column":"B"}}}"#,
            r#"{"id":"B","source":{"sheetColumn":{"sheetId":"s1","column":"C"}}}"#,
            r#"{"id":"C","source":{"sheetColumn":{"sheetId":"s1","column":"D"}},"caption":"Theirs"}"#,
        ]
    );
}

/// Somebody moves the note away, and then its old row goes. A text says nothing about the
/// place, so it still reaches the note.
#[test]
fn a_text_outlives_the_old_place_of_its_note() {
    let before = object(NOTE);
    let edited = patch(&before, r#"{"text":"Mine"}"#);
    let mut made_first = with(&before);
    let undo = made_first.change_as_this_person(edited.clone()).unwrap();

    for (mut document, mine, made_by, text) in [
        (with(&before), edited, MadeBy::ThisPerson, "Mine"),
        (made_first, undo, MadeBy::Undo, "Old"),
    ] {
        let sheet = SheetId::new("s1").unwrap();
        let away = patch(&before, r#"{"cell":"C9"}"#);
        document.change_made_by(away.clone(), MadeBy::Peer).unwrap();
        let shift = Shift::Lines(LineShift::Remove(Lines::new(Axis::Row, 2, 1).unwrap()));
        let moved = MovedCells::on_sheet(&sheet, shift).made_by(MadeBy::Peer);
        document
            .move_cells(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();

        let waiting = [Change::Document(mine)];
        let theirs = vec![Change::Document(away), Change::Shift { sheet, shift }];
        let passed = PassedEdit::new(&waiting, theirs, &A1Text).unwrap();
        for change in passed.left {
            let Change::Document(changes) = change else {
                panic!("a patch stays one: {change:?}");
            };
            document.change_made_by(changes, made_by).unwrap();
        }

        let expected = format!(r#"{{"id":"o","cell":"C8","text":"{text}"}}"#);
        assert_eq!(now(&document, &before), Some(object(("note", &expected))));
    }
}

#[test]
fn a_patch_never_brings_an_object_back() {
    let before = object(NOTE);
    let mut document = Document::with_sheets(&["s1"]);

    let refusal = document
        .change_made_by(patch(&before, r#"{"text":"Late"}"#), MadeBy::Peer)
        .unwrap_err();
    assert_eq!(
        refusal,
        DocumentRefusal::Object(ObjectRefusal::NotFound(ObjectKey::of(
            &before,
            &on_sheet("s1")
        )))
    );
}
