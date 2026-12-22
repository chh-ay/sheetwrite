use std::collections::BTreeMap;

use crate::note::Note;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;

/// A cell has one note at most.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for (scope, keys) in previous.keys_by_scope(ObjectType::Note) {
        let ids_by_cell: BTreeMap<_, _> = keys
            .into_iter()
            .filter_map(|key| as_note(objects.object(key)?))
            .map(|note| (note.cell, &note.id))
            .collect();

        let second = objects.iter(scope, ObjectType::Note).find(|object| {
            as_note(object).is_some_and(|note| {
                let changed_id = ids_by_cell.get(&note.cell);
                changed_id.is_some_and(|&id| *id != note.id)
            })
        });

        if let Some(object) = second {
            return Err(ObjectRefusal::CellHasNote(ObjectKey::of(object, scope)));
        }
    }

    Ok(())
}

const fn as_note(object: &DocumentObject) -> Option<&Note> {
    let DocumentObject::Note(note) = object else {
        return None;
    };

    Some(note)
}
