//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod data_model;
mod names;
mod overlap;
mod saved_queries;

use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use overlap::object_in_the_way;

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    if let Some(note) = object_in_the_way(objects, previous, ObjectType::Note) {
        return Err(ObjectRefusal::CellHasNote(note));
    }

    if let Some(merge) = object_in_the_way(objects, previous, ObjectType::Merge) {
        return Err(ObjectRefusal::OverlapsMerge(merge));
    }

    data_model::check(objects, previous)?;
    saved_queries::check(objects, previous)
}

fn workbook_key(object: &DocumentObject) -> ObjectKey {
    ObjectKey::of(object, &ObjectScope::Workbook)
}

/// Which of two objects that exclude each other was there before.
fn other_than_changed(previous: &ObjectChanges, one: ObjectKey, other: ObjectKey) -> ObjectKey {
    if previous.get(&one).is_some() {
        other
    } else {
        one
    }
}
