use sheetwrite_base::{Axis, LineShift, Lines, Shift};

use crate::change::Change;
use crate::change::{passed_edits::PassedEdit, MoveChange};
use crate::document::tests::on_sheet;
use crate::document::{Document, DocumentChanges, DocumentRefusal};
use crate::formula::a1_text::A1Text;
use crate::ids::SheetId;
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::record::from_json;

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

        let theirs = Change::Move(MoveChange::Shift {
            sheet: sheet.clone(),
            shift,
        });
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
        let moved_lines = Change::Move(MoveChange::Shift { sheet, shift });
        let theirs = vec![Change::Document(away), moved_lines];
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
