//! How objects with formulas follow an edit. One of them can become several, and
//! rules that differ only in their cells become one.

use super::moved_formulas::pieces_after_move;
use super::{refusal_of, Document};
use crate::formula::FormulaReferences;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{MadeBy, MovedCells};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;

/// Adds to `changes`, which has those of all other objects, what the edit does to
/// the ones that follow it on demand. Their formulas have been read, see
/// [`crate::objects::Objects::read_formulas`].
#[inline(never)]
pub(super) fn follow_family(
    document: &Document,
    moved: &MovedCells<'_>,
    formulas: &dyn FormulaReferences,
    mut changes: ObjectChanges,
) -> Result<ObjectChanges, ObjectRefusal> {
    let mut arrivals = Vec::new();
    for (scope, object) in document.objects.concerned_by(&moved.sheet_ids()) {
        if !object.follows_on_demand() {
            continue;
        }

        let key = ObjectKey::of(object, scope);
        let references = document.objects.references(&key);
        let after = pieces_after_move(object, scope, moved, references, formulas)
            .map_err(|refusal| refusal_of(refusal, key.clone()))?;
        let Some(pieces) = after else {
            continue;
        };

        let mut on_own_sheet = pieces.on_own_sheet.into_iter();
        let first = on_own_sheet.next().map(SharedObject::from);
        changes.insert(key, first);
        for piece in on_own_sheet {
            document.add_with_free_id(&mut changes, scope, piece);
        }

        arrivals.extend(pieces.on_target_sheet);
    }

    if let Some(target_sheet_id) = moved.target_sheet_id() {
        let scope = ObjectScope::Sheet(target_sheet_id.clone());
        document.make_room_for_rules(&mut changes, &scope, &arrivals, formulas)?;
        for object in arrivals {
            document.add_part(&mut changes, &scope, object);
        }
    }

    match moved.maker() {
        MadeBy::ThisPerson | MadeBy::Peer => document.join_equal_rules(&mut changes, formulas),
        // Whoever goes back writes the rules as they were, so none of them may have the cells of
        // another one.
        MadeBy::Undo | MadeBy::TakingBack => {}
    }
    Ok(changes)
}

impl Document {
    /// Makes the part whole again if the rest of its object is there.
    fn add_part(&self, changes: &mut ObjectChanges, scope: &ObjectScope, part: DocumentObject) {
        let key = ObjectKey::of(&part, scope);
        let whole = self
            .object_after(changes, &key)
            .and_then(|other| part.joined_with(other));

        if let Some(object) = whole {
            changes.insert(key, Some(object.into()));
        } else {
            self.add_with_free_id(changes, scope, part);
        }
    }

    fn add_with_free_id(
        &self,
        changes: &mut ObjectChanges,
        scope: &ObjectScope,
        added: DocumentObject,
    ) {
        let mut object = added;
        let own_key = ObjectKey::of(&object, scope);
        let with_id = |id: &ObjectId| ObjectKey {
            id: id.clone(),
            ..own_key.clone()
        };
        let is_taken = |id: &ObjectId| self.object_after(changes, &with_id(id)).is_some();
        let id = own_key.id.clone().first_free(is_taken);
        let key = with_id(&id);

        object.set_id(id);
        changes.insert(key, Some(object.into()));
    }
}
