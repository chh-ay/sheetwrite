//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod data_model;
mod merges;
mod names;
mod notes;
mod saved_queries;

use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::id::ObjectScope;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    notes::check(objects, previous)?;
    merges::check(objects, previous)?;
    data_model::check(objects, previous)?;
    saved_queries::check(objects, previous)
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
