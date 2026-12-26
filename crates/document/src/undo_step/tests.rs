use super::{OthersChange, UndoStep};
use crate::change::{Change, Undo};
use crate::document::DocumentChanges;
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::tabs::Tabs;

#[test]
fn an_undo_leaves_alone_a_note_that_somebody_else_changed() {
    let note = |id: &str| ObjectKey {
        scope: ObjectScope::Sheet(SheetId::new("s1").unwrap()),
        object_type: ObjectType::Note,
        id: ObjectId::new(id).unwrap(),
    };
    let removes_both = DocumentChanges {
        objects: ObjectChanges::default().removing(vec![note("n1"), note("n2")]),
        ..DocumentChanges::default()
    };
    let undo = Undo::new(vec![Change::Document(removes_both)]);
    let mut step = UndoStep::new(undo, 1, &Tabs::default());

    let theirs = vec![OthersChange::Object(note("n1"))];
    let for_step_before = step.go_past(theirs, &A1Text).unwrap();
    assert!(
        matches!(for_step_before.as_slice(), [OthersChange::Object(key)] if *key == note("n1"))
    );
    assert!(!step.is_empty());

    step.go_past(vec![OthersChange::Object(note("n2"))], &A1Text)
        .unwrap();
    assert!(step.is_empty());
}

/// I undo the text of a note that somebody else has moved since.
#[test]
fn an_undo_gives_up_only_the_fields_that_somebody_else_changed() {
    let scope = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let note = r#"{"cell":"B2","text":"New"}"#;
    let id = ObjectId::new("n1").unwrap();
    let read = DocumentObject::read_new(ObjectType::Note, &id, note).unwrap();
    let patch = |fields: &str| ObjectPatch::read(scope.clone(), &read, fields).unwrap();
    let change = |patch: ObjectPatch| {
        Change::Document(DocumentChanges {
            patches: vec![patch],
            ..DocumentChanges::default()
        })
    };
    let mine = patch(r#"{"text":"Old","shown":true}"#);
    let left_of = |fields: &str| {
        let undo = Undo::new(vec![change(mine.clone())]);
        let mut step = UndoStep::new(undo, 1, &Tabs::default());
        let theirs = OthersChange::of_all(&[change(patch(fields))], &Tabs::default());
        step.go_past(theirs, &A1Text).unwrap();
        step
    };

    let moved = left_of(r#"{"cell":"D4"}"#);
    let written = left_of(r#"{"text":"Theirs"}"#);

    let fields = |step: &UndoStep| match step.undo.changes() {
        [Change::Document(own)] => own.patches[0].applied_to(&read).unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(fields(&moved), *mine.whole());
    assert_eq!(fields(&written), *patch(r#"{"shown":true}"#).whole());
    assert!(left_of(r#"{"text":"Theirs","shown":false}"#).is_empty());
}
