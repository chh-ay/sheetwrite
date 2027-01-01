use super::{LeftOfStep, OthersChange, PassingChanges, UndoStep};
use crate::change::edit_part::EditPart;
use crate::document::DocumentChanges;
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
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
    let changed = |id: &str| OthersChange::Object(note(id));

    let mut left_after = |id: &str| {
        let mut theirs = PassingChanges::from(vec![changed(id)]);
        step.go_past(&mut theirs, &A1Text).unwrap();
        let [OthersChange::Object(passed_on)] = theirs.changes.as_slice() else {
            panic!("the older steps have to know of it, too")
        };
        assert_eq!(*passed_on, note(id));

        let LeftOfStep::Parts(left) = step.left().unwrap() else {
            panic!("nothing was moved")
        };
        (left.parts.len(), left.objects)
    };

    assert_eq!(left_after("n1"), (1, vec![note("n1")]));
    assert_eq!(left_after("n2"), (0, vec![note("n1"), note("n2")]));
}
