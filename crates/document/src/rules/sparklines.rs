use sheetwrite_base::CellPos;

use super::other_than_changed;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;
use crate::sorted_positions::sorted_positions;

struct Placed<'a> {
    cell: CellPos,
    object: &'a DocumentObject,
}

/// A cell is in one sparkline group at most.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for scope in previous.scopes(ObjectType::SparklineGroup) {
        let mut placed = Vec::new();
        for object in objects.iter(scope, ObjectType::SparklineGroup) {
            if let Some(OnDemandObject::SparklineGroup(group)) = object.on_demand() {
                let cells = group.sparklines.as_slice().iter().map(|one| one.cell);
                placed.extend(cells.map(|cell| Placed { cell, object }));
            }
        }

        if let Some(both) = first_shared_cell(&placed) {
            let [one_key, other_key] = both.map(|placed| ObjectKey::of(placed.object, scope));
            let in_the_way = other_than_changed(previous, one_key, other_key);
            return Err(ObjectRefusal::CellHasSparkline(in_the_way));
        }
    }

    Ok(())
}

fn first_shared_cell<'a>(placed: &'a [Placed<'a>]) -> Option<[&'a Placed<'a>; 2]> {
    let cell_of = |position: usize| placed.get(position).map(|one| one.cell);
    let by_cell = sorted_positions(placed.len(), &|one, other| {
        cell_of(one).cmp(&cell_of(other))
    });

    by_cell.array_windows().find_map(|&[position, next]| {
        let both = [placed.get(position)?, placed.get(next)?];
        (both[0].cell == both[1].cell).then_some(both)
    })
}
