use super::{OthersChange, PassingChanges, UndoStep};
use crate::change::edit_part::{EditPart, InPlaceChange};
use crate::change::Change;
use crate::document::DocumentChanges;
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::undo_step::undo::{Undo, UndoPart};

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
    let mut step = UndoStep::new(
        Undo::new(vec![UndoPart::from(EditPart::InPlace(vec![
            removes_both.into()
        ]))]),
        1,
    );
    let changed = |id: &str| OthersChange::Object {
        key: note(id),
        fields: None,
        cells: Vec::new(),
    };

    let mut theirs = PassingChanges::from(vec![changed("n1")]);
    step.go_past(&mut theirs, &A1Text).unwrap();
    assert!(
        matches!(theirs.changes.as_slice(), [OthersChange::Object { key, .. }] if *key == note("n1"))
    );
    assert!(!step.is_empty());

    let mut theirs = PassingChanges::from(vec![changed("n2")]);
    step.go_past(&mut theirs, &A1Text).unwrap();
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
    let changes = |patch: ObjectPatch| DocumentChanges {
        patches: vec![patch],
        ..DocumentChanges::default()
    };
    let mine = patch(r#"{"text":"Old","shown":true}"#);
    let left_of = |fields: &str| {
        let part = EditPart::InPlace(vec![changes(mine.clone()).into()]);
        let mut step = UndoStep::new(Undo::new(vec![UndoPart::from(part)]), 1);
        let theirs = OthersChange::of(&Change::Document(changes(patch(fields))));
        step.go_past(&mut theirs.into(), &A1Text).unwrap();
        step
    };

    let moved = left_of(r#"{"cell":"D4"}"#);
    let written = left_of(r#"{"text":"Theirs"}"#);

    let fields = |step: &UndoStep| {
        let left: Vec<_> = step.edits[0].undo.parts()[0].part.in_place().collect();
        match left.as_slice() {
            [InPlaceChange::Objects(own)] => own.patches[0].applied_to(&read).unwrap(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(fields(&moved), *mine.whole());
    assert_eq!(fields(&written), *patch(r#"{"shown":true}"#).whole());
    assert!(left_of(r#"{"text":"Theirs","shown":false}"#).is_empty());
}
