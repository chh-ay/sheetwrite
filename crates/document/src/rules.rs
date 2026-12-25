//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod dashboard_items;
mod data_model;
mod kept_parts;
mod named_views;
mod names;
mod overlap;
mod pictures;
mod pivots;
mod saved_queries;
mod slicers;
mod sparklines;
mod tables;
mod workbook_names;

use crate::contents::Contents;
use crate::ids::ObjectScope;
use crate::images::Images;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use overlap::object_in_the_way;
pub(crate) use tables::merges_on;
pub(crate) use tables::merges_on_tables;

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(
    objects: &Objects,
    images: &Images,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    if let Some(note) = object_in_the_way(objects, previous, ObjectType::Note) {
        return Err(ObjectRefusal::CellHasNote(note));
    }

    if let Some(merge) = object_in_the_way(objects, previous, ObjectType::Merge) {
        return Err(ObjectRefusal::OverlapsMerge(merge));
    }

    workbook_names::check(objects, previous)?;

    // An object of these types was read, so their code is there.
    if previous
        .iter()
        .any(|(key, _)| key.object_type.is_on_demand())
    {
        check_on_demand_family(objects, images, contents, previous)?;
    }

    check_tables(objects, previous)
}

/// No merge is put on a table, and no table on another one.
pub(crate) fn check_tables(
    objects: &Objects,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    if objects.has(ObjectType::Table) {
        tables::check(objects, previous)
    } else {
        Ok(())
    }
}

#[inline(never)]
fn check_on_demand_family(
    objects: &Objects,
    images: &Images,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    pictures::check(objects, images, previous)?;
    kept_parts::check(objects, contents, previous)?;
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
    if previous.get(&one).is_some() {
        other
    } else {
        one
    }
}
