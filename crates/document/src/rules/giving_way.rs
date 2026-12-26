//! What goes when objects that exclude each other meet through somebody else's edit or in a
//! file. Everyone's document comes to the same by itself. A person's own edit or undo is
//! refused instead, so that the person hears of it.

use std::collections::BTreeSet;

use sheetwrite_base::Area;

use super::tables::merges_on_tables;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::objects::Objects;

/// The object that was there first stays, and of two that came together the one with the
/// smaller id. A merge gives way to a table either way.
pub(crate) fn giving_way(objects: &Objects, changed: &ObjectChanges) -> BTreeSet<ObjectKey> {
    let mut leaving = merges_on_tables(objects, changed);
    if crate::rules::is_planted("nobody-gives-way") {
        return leaving;
    }

    for (key, _) in changed.iter() {
        let Some(area) = objects.object(key).and_then(taken_area) else {
            continue;
        };
        let others = objects.meeting(&key.scope, key.object_type, &[area]);
        let mut staying = others
            .into_iter()
            .map(|other| ObjectKey::of(other, &key.scope))
            .filter(|other| other != key && !leaving.contains(other));

        if staying.any(|other| changed.get(&other).is_none() || other < *key) {
            leaving.insert(key.clone());
        }
    }

    leaving
}

/// The cells that it shares with no other object of its type.
const fn taken_area(object: &DocumentObject) -> Option<Area> {
    if let DocumentObject::Note(note) = object {
        Some(Area::new(note.cell, note.cell))
    } else if let DocumentObject::Merge(merge) = object {
        Some(merge.area.area())
    } else {
        None
    }
}
