use super::overlap::object_in_the_way;
use crate::document::object::change::ObjectChanges;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;

/// A cell is in one sparkline group at most.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    object_in_the_way(objects, previous, ObjectType::SparklineGroup)
        .map_or(Ok(()), |group| Err(ObjectRefusal::CellHasSparkline(group)))
}
