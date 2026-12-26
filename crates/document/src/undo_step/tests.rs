use super::already_closed::AlreadyClosed;
use super::{OthersChange, UndoStep};
use crate::change::{Change, Undo};
use crate::document::DocumentChanges;
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object_type::ObjectType;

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
        Undo::new(vec![Change::Document(removes_both)]),
        1,
        AlreadyClosed::default(),
    );
    let changed = |id: &str| OthersChange::Object {
        key: note(id),
        cells: Vec::new(),
    };

    let theirs = vec![changed("n1")];
    let for_step_before = step.go_past(theirs, &A1Text).unwrap();
    assert!(
        matches!(for_step_before.as_slice(), [OthersChange::Object { key, .. }] if *key == note("n1"))
    );
    assert!(!step.is_empty());

    step.go_past(vec![changed("n2")], &A1Text).unwrap();
    assert!(step.is_empty());
}
