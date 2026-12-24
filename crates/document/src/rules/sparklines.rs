use super::overlap::object_in_the_way;
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;
use crate::repeats::first_repeat;

/// A cell has one sparkline at most.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    if let Some(group) = object_in_the_way(objects, previous, ObjectType::SparklineGroup) {
        return Err(ObjectRefusal::CellHasSparkline(group));
    }

    for (key, _) in previous.iter() {
        let object = objects.object(key).and_then(|object| object.on_demand());
        let Some(OnDemandObject::SparklineGroup(group)) = object else {
            continue;
        };

        let sparklines = group.sparklines.as_slice();
        let has_two_on_a_cell = first_repeat(sparklines.len(), &|one, other| {
            sparklines[one].cell.cmp(&sparklines[other].cell)
        })
        .is_some();
        if has_two_on_a_cell {
            return Err(ObjectRefusal::CellHasSparkline(key.clone()));
        }
    }

    Ok(())
}
