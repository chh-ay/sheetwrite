//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod dashboard_items;
mod data_model;
mod merges;
mod named_views;
mod names;
mod notes;
mod pictures;
mod pivots;
mod saved_queries;
mod slicers;
mod sparklines;
pub(crate) mod tables;
mod workbook_names;

use crate::ids::ObjectScope;
use crate::images::Images;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(
    objects: &Objects,
    images: &Images,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    notes::check(objects, previous)?;
    merges::check(objects, previous)?;
    tables::check(objects, previous)?;
    workbook_names::check(objects, previous)?;
    pictures::check(objects, images, previous)?;
    named_views::check(objects, previous)?;
    sparklines::check(objects, previous)?;
    data_model::check(objects, previous)?;
    saved_queries::check(objects, previous)?;
    pivots::check(objects, previous)?;
    slicers::check(objects, previous)?;
    dashboard_items::check(objects, previous)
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
