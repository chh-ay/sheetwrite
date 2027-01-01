//! No table overlaps another one or a merge. Where they meet without one person
//! having put them there, the table stays and the merge goes: Excel has no table with
//! merged cells.

use sheetwrite_base::Area;

use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for (key, _) in previous.iter() {
        let Some(object) = objects.object(key) else {
            continue;
        };

        if let DocumentObject::Table(table) = object {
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

/// As in Excel, a person's own change leaves every table a row for data. One that has lost
/// its rows by somebody else's edit can still be changed.
pub(crate) fn check_that_rows_stay(
    objects: &Objects,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    let has_no_rows = |object: &DocumentObject| matches!(object, DocumentObject::Table(table) if table.cells().data_rows().is_none());

    for (key, before) in previous.iter() {
        let loses_them = objects.object(key).is_some_and(has_no_rows);
        if loses_them && !before.is_some_and(has_no_rows) {
            return Err(ObjectRefusal::TableDoesntFitItsArea(key.clone()));
        }
    }

    Ok(())
}

/// The merges that must go because they meet a table, whichever of the two has
/// changed. Their cells keep what they hold.
pub(crate) fn merges_on_tables(objects: &Objects, changed: &ObjectChanges) -> Vec<ObjectKey> {
    let mut leaving = Vec::new();
    for (key, _) in changed.iter() {
        match objects.object(key) {
            Some(DocumentObject::Table(table)) => {
                leaving.extend(merges_on(objects, &key.scope, table.area));
            }
            Some(DocumentObject::Merge(merge)) => {
                let area = merge.area.area();
                if objects.are_on(&key.scope, ObjectType::Table, area) {
                    leaving.push(key.clone());
                }
            }
            _ => {}
        }
    }
    leaving.sort_unstable();
    leaving.dedup();

    leaving
}

pub(crate) fn merges_on(objects: &Objects, scope: &ObjectScope, table: Area) -> Vec<ObjectKey> {
    let merges = objects.meeting(scope, ObjectType::Merge, &[table]);

    merges
        .into_iter()
        .map(|merge| ObjectKey::of(merge, scope))
        .collect()
}

/// The first object of the type, besides the one with this key, on these cells
/// of its sheet.
fn first_on(
    area: Area,
    objects: &Objects,
    key: &ObjectKey,
    object_type: ObjectType,
) -> Option<ObjectKey> {
    let on_these_cells = objects.meeting(&key.scope, object_type, &[area]);
    let mut keys = on_these_cells
        .into_iter()
        .map(|object| ObjectKey::of(object, &key.scope));

    keys.find(|other| other != key)
}

/// `None` for an object that is neither a table nor a merge.
fn area_of(object: &DocumentObject) -> Option<Area> {
    if let DocumentObject::Table(table) = object {
        Some(table.area)
    } else if let DocumentObject::Merge(merge) = object {
        Some(merge.area.area())
    } else {
        None
    }
}
