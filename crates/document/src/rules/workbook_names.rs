//! A name belongs to one table, and no defined name is spelled like a table.
//! Excel refuses such a name on every sheet, but lets a table take the name of
//! one. We refuse both, because a formula could mean either.

use super::names::NamesInUse;
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use crate::text_rules::folded;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let is_concerned = previous
        .iter()
        .any(|(key, _)| matches!(key.object_type, ObjectType::Table | ObjectType::DefinedName));
    if !is_concerned {
        return Ok(());
    }

    let mut tables = NamesInUse::new(previous);
    for (key, object) in objects.all() {
        if let DocumentObject::Table(table) = object {
            tables.add(folded(table.name.as_str()), key.clone())?;
        }
    }

    // The objects of one scope follow each other.
    let mut scope = None;
    let mut names = NamesInUse::new(previous);
    for (key, object) in objects.all() {
        let DocumentObject::DefinedName(defined) = object else {
            continue;
        };

        if scope != Some(&key.scope) {
            scope = Some(&key.scope);
            names = NamesInUse::new(previous);
        }

        let name = folded(defined.name.as_str());
        tables.check_free(&name, key)?;
        names.add(name, key.clone())?;
    }

    Ok(())
}
