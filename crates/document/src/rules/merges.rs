use std::collections::BTreeMap;

use sheetwrite_base::Area;

use crate::merge::Merge;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::id::ObjectScope;
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;

/// Merges don't overlap.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for (scope, keys) in previous.keys_by_scope(ObjectType::Merge) {
        let changed_rows = keys
            .iter()
            .filter_map(|key| as_merge(objects.object(key)?))
            .map(|merge| (first_row(merge), last_row(merge)))
            .reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)));

        let Some((first, last)) = changed_rows else {
            continue;
        };

        // Only a changed merge can overlap another one.
        let mut near: Vec<_> = objects
            .iter(scope, ObjectType::Merge)
            .filter_map(as_merge)
            .filter(|merge| first <= last_row(merge) && first_row(merge) <= last)
            .collect();
        near.sort_unstable_by_key(|merge| merge.area.first());

        let Some((one, other)) = first_overlap(&near) else {
            continue;
        };

        let one_key = key_of(one, scope);
        let in_the_way = if previous.0.contains_key(&one_key) {
            key_of(other, scope)
        } else {
            one_key
        };

        return Err(ObjectRefusal::OverlapsMerge(in_the_way));
    }

    Ok(())
}

/// Goes down the rows and keeps, by first column, the merges that reach the
/// current row. They don't overlap, so only the nearest one to the left of a
/// merge's end can overlap it.
fn first_overlap<'a>(merges_by_row: &[&'a Merge]) -> Option<(&'a Merge, &'a Merge)> {
    let mut open: BTreeMap<u32, &Merge> = BTreeMap::new();
    for &merge in merges_by_row {
        let (first_column, last_column) = columns(merge.area.area());

        while let Some((&nearest_column, &nearest)) = open.range(..=last_column).next_back() {
            if last_row(nearest) < first_row(merge) {
                open.remove(&nearest_column);
            } else if columns(nearest.area.area()).1 < first_column {
                break;
            } else {
                return Some((nearest, merge));
            }
        }

        open.insert(first_column, merge);
    }

    None
}

const fn as_merge(object: &DocumentObject) -> Option<&Merge> {
    let DocumentObject::Merge(merge) = object else {
        return None;
    };

    Some(merge)
}

const fn first_row(merge: &Merge) -> u32 {
    merge.area.first().row.index()
}

const fn last_row(merge: &Merge) -> u32 {
    merge.area.area().last().row.index()
}

const fn columns(area: Area) -> (u32, u32) {
    (area.first().col.index(), area.last().col.index())
}

fn key_of(merge: &Merge, scope: &ObjectScope) -> ObjectKey {
    ObjectKey {
        scope: scope.clone(),
        object_type: ObjectType::Merge,
        id: merge.id.clone(),
    }
}
