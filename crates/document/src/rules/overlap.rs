use sheetwrite_base::Area;

use super::other_than_changed;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use crate::sorted_positions::sorted_positions;

/// `None` for an object of another type.
pub(super) type AreaOf = fn(&DocumentObject) -> Option<Area>;

struct Placed<'a> {
    area: Area,
    object: &'a DocumentObject,
}

/// The object that is in the way of a changed one of the same type: the one that
/// didn't change, if there is one.
pub(super) fn object_in_the_way(
    objects: &Objects,
    previous: &ObjectChanges,
    object_type: ObjectType,
    area_of: AreaOf,
) -> Option<ObjectKey> {
    previous.scopes(object_type).into_iter().find_map(|scope| {
        let changed = previous.keys(scope, object_type);
        let changed_rows = changed
            .filter_map(|key| area_of(objects.object(key)?))
            .map(|area| (first_row(area), last_row(area)))
            .reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)));
        let (first, last) = changed_rows?;

        // Only a changed object can overlap another one.
        let near: Vec<_> = objects
            .iter(scope, object_type)
            .filter_map(|object| {
                let area = area_of(object)?;
                let is_near = first <= last_row(area) && first_row(area) <= last;
                is_near.then_some(Placed { area, object })
            })
            .collect();

        let [one_key, other_key] =
            first_overlap(&near)?.map(|placed| ObjectKey::of(placed.object, scope));

        Some(other_than_changed(previous, one_key, other_key))
    })
}

/// Goes down the rows and keeps, by column, the areas that reach the current row.
/// They don't overlap, so only the nearest one to the left of an area's end can
/// overlap it.
fn first_overlap<'a>(objects: &'a [Placed<'a>]) -> Option<[&'a Placed<'a>; 2]> {
    let row_of = |position: usize| objects.get(position).map(|placed| first_row(placed.area));
    let by_row = sorted_positions(objects.len(), &|one, other| row_of(one).cmp(&row_of(other)));

    let mut open: Vec<&Placed<'_>> = Vec::new();
    for placed in by_row
        .into_iter()
        .filter_map(|position| objects.get(position))
    {
        let last_column = placed.area.last().col;

        loop {
            let place = open.partition_point(|other| other.area.first().col <= last_column);
            let nearest = place
                .checked_sub(1)
                .and_then(|left| open.get(left).copied());
            match nearest {
                Some(other) if last_row(other.area) < first_row(placed.area) => {
                    open.remove(place - 1);
                }
                Some(other) if other.area.last().col >= placed.area.first().col => {
                    return Some([other, placed]);
                }
                Some(_) | None => {
                    open.insert(place, placed);
                    break;
                }
            }
        }
    }

    None
}

const fn first_row(area: Area) -> u32 {
    area.first().row.index()
}

const fn last_row(area: Area) -> u32 {
    area.last().row.index()
}
