//! A name belongs to one table, and no defined name is spelled like a table.
//! Excel refuses such a name on every sheet, but lets a table take the name of
//! one. We refuse both, because a formula could mean either.

use sheetwrite_base::name_key;

use super::names::check_names;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;

const TYPES: [ObjectType; 2] = [ObjectType::DefinedName, ObjectType::Table];

/// Whether a new table can't have this name.
pub(crate) fn is_taken(objects: &Objects, name: &str) -> bool {
    objects.named(&TYPES, &name_key(name)).next().is_some()
}

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_table = |key: &ObjectKey| key.object_type == ObjectType::Table;

    check_names(objects, previous, &TYPES, &|(one, _), (other, _)| {
        is_table(one) || is_table(other) || one.scope == other.scope
    })
}
