//! No table overlaps another one or a merge.

use sheetwrite_base::Area;

use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for (key, _) in previous.iter() {
        let Some(object) = objects.object(key) else {
            continue;
        };

        if let Some(OnDemandObject::Table(table)) = object.on_demand() {
            if !table.fits_its_area() {
                return Err(ObjectRefusal::TableDoesntFitItsArea(key.clone()));
            }

            if let Some(merge) = first_on(table.area, objects, key, ObjectType::Merge) {
                return Err(ObjectRefusal::OverlapsMerge(merge));
            }
        }

        let Some(area) = area_of(object) else {
            continue;
        };
        if let Some(table) = first_on(area, objects, key, ObjectType::Table) {
            return Err(ObjectRefusal::OverlapsTable(table));
        }
    }

    Ok(())
}

/// The first object of the type, besides the one with this key, on these cells
/// of its sheet.
fn first_on(
    area: Area,
    objects: &Objects,
    key: &ObjectKey,
    object_type: ObjectType,
) -> Option<ObjectKey> {
    let others = objects.iter(&key.scope, object_type);
    let mut in_the_way = others.filter(|other| {
        let is_itself = object_type == key.object_type && *other.id() == key.id;
        !is_itself && area_of(other).is_some_and(|taken| taken.intersects(area))
    });

    in_the_way
        .next()
        .map(|object| ObjectKey::of(object, &key.scope))
}

/// `None` for an object that is neither a table nor a merge.
fn area_of(object: &DocumentObject) -> Option<Area> {
    if let Some(OnDemandObject::Table(table)) = object.on_demand() {
        Some(table.area)
    } else if let DocumentObject::Merge(merge) = object {
        Some(merge.area.area())
    } else {
        None
    }
}
