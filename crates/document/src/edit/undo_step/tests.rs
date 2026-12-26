use super::{OthersChange, PassingChanges, UndoStep};
use crate::cells::formula::a1_text::A1Text;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object_type::ObjectType;
use crate::document::DocumentChanges;
use crate::edit::change::edit_part::EditPart;
use crate::edit::undo_step::undo::Undo;
use crate::edit::undo_step::undo::UndoPart;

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
