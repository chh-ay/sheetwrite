//! No table overlaps another one or a merge.

use sheetwrite_base::Area;

use super::merge_area;
use super::overlap::object_in_the_way;
use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;

pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for (key, _) in previous.iter() {
        let Some(object) = objects.object(key) else {
            continue;
        };

        if let DocumentObject::Table(table) = object {
            if !table.fits_its_area() {
                return Err(ObjectRefusal::TableDoesntFitItsArea(key.clone()));
            }

            if let Some(merge) = first_on(table.area, objects, &key.scope, ObjectType::Merge) {
                return Err(ObjectRefusal::OverlapsMerge(merge));
            }
        }

        if let Some(area) = merge_area(object) {
            if let Some(table) = first_on(area, objects, &key.scope, ObjectType::Table) {
                return Err(ObjectRefusal::OverlapsTable(table));
            }
        }
    }

    object_in_the_way(objects, previous, ObjectType::Table, table_area)
        .map_or(Ok(()), |table| Err(ObjectRefusal::OverlapsTable(table)))
}

fn first_on(
    area: Area,
    objects: &Objects,
    scope: &ObjectScope,
    object_type: ObjectType,
) -> Option<ObjectKey> {
    let mut there = objects.iter(scope, object_type);
    let first = there.find(|object| {
        let other = merge_area(object).or_else(|| table_area(object));
        other.is_some_and(|taken| taken.intersects(area))
    });

    first.map(|object| ObjectKey::of(object, scope))
}

const fn table_area(object: &DocumentObject) -> Option<Area> {
    let DocumentObject::Table(table) = object else {
        return None;
    };

    Some(table.area)
}
