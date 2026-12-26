//! A name belongs to one table, and no defined name is spelled like a table.
//! Excel refuses such a name on every sheet, but lets a table take the name of
//! one. We refuse both, because a formula could mean either.

use super::names::check_names;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;

const TYPES: [ObjectType; 2] = [ObjectType::DefinedName, ObjectType::Table];

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_table = |key: &ObjectKey| key.object_type == ObjectType::Table;

    check_names(objects, previous, &TYPES, &|(one, _), (other, _)| {
        is_table(one) || is_table(other) || one.scope == other.scope
    })
}
