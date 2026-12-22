//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod data_model;
mod names;
mod overlap;
mod saved_queries;
pub(crate) mod tables;
mod workbook_names;

use sheetwrite_base::Area;

use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use overlap::object_in_the_way;

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    if let Some(note) = object_in_the_way(objects, previous, ObjectType::Note, note_area) {
        return Err(ObjectRefusal::CellHasNote(note));
    }

    if let Some(merge) = object_in_the_way(objects, previous, ObjectType::Merge, merge_area) {
        return Err(ObjectRefusal::OverlapsMerge(merge));
    }

    tables::check(objects, previous)?;
    workbook_names::check(objects, previous)?;
    data_model::check(objects, previous)?;
    saved_queries::check(objects, previous)
}

const fn note_area(object: &DocumentObject) -> Option<Area> {
    let DocumentObject::Note(note) = object else {
        return None;
    };

    Some(Area::new(note.cell, note.cell))
}

const fn merge_area(object: &DocumentObject) -> Option<Area> {
    let DocumentObject::Merge(merge) = object else {
        return None;
    };

    Some(merge.area.area())
}

fn workbook_key(object: &DocumentObject) -> ObjectKey {
    ObjectKey::of(object, &ObjectScope::Workbook)
}

/// Which of two objects that exclude each other was there before.
fn other_than_changed(previous: &ObjectChanges, one: ObjectKey, other: ObjectKey) -> ObjectKey {
    if previous.0.contains_key(&one) {
        other
    } else {
        one
    }
}
