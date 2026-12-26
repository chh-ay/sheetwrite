use super::names::check_names;
use crate::document::object::change::ObjectChanges;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;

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
