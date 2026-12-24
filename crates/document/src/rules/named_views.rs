use super::names::check_names;
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;

/// The views of a sheet have different names.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    check_names(objects, previous, &[ObjectType::NamedView], &|(one, _),
                                                               (
        other,
        _,
    )| {
        one.scope == other.scope
    })
}
