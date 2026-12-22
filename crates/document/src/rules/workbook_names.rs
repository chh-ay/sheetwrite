//! A name belongs to one table, and no defined name is spelled like a table.
//! Excel refuses such a name on every sheet, but lets a table take the name of
//! one. We refuse both, because a formula could mean either.

use super::names::{check_names, folded, NamedObject};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;

const NAMED_TYPES: [ObjectType; 2] = [ObjectType::Table, ObjectType::DefinedName];

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_concerned = previous
        .iter()
        .any(|(key, _)| NAMED_TYPES.contains(&key.object_type));
    if !is_concerned {
        return Ok(());
    }

    let mut tables = Vec::new();
    let mut names = Vec::new();
    for (scope, object) in objects.of_types(&NAMED_TYPES) {
        let named = |name| NamedObject {
            table_id: None,
            name: folded(name),
            scope,
            object,
        };

        if let Some(OnDemandObject::Table(table)) = object.on_demand() {
            tables.push(named(table.name.as_str()));
        } else if let Some(OnDemandObject::DefinedName(defined)) = object.on_demand() {
            names.push(named(defined.name.as_str()));
        } else {
            // Only the two types are asked for.
        }
    }

    check_names(&tables, previous)?;
    for in_one_scope in names.chunk_by(|one, other| one.scope == other.scope) {
        check_names(&[&tables, in_one_scope].concat(), previous)?;
    }

    Ok(())
}
