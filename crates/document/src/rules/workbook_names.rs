//! A name belongs to one table, and no defined name is spelled like a table.
//! Excel refuses such a name on every sheet, but lets a table take the name of
//! one. We refuse both, because a formula could mean either.

use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::{name_in_formulas, Objects};
use crate::text_rules::folded;

/// Costs what has changed, not what the workbook holds.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for (key, _) in previous.iter() {
        let Some(name) = objects.object(key).and_then(name_in_formulas) else {
            continue;
        };

        let folded_name = folded(name);
        let in_the_way = objects
            .named(&folded_name)
            .find(|other| other != key && exclude_each_other(key, other));
        if let Some(taken_by) = in_the_way {
            return Err(ObjectRefusal::NameTaken(taken_by));
        }
    }

    Ok(())
}

/// Whether two objects can't have the same name.
fn exclude_each_other(one: &ObjectKey, other: &ObjectKey) -> bool {
    let is_table = |key: &ObjectKey| key.object_type == ObjectType::Table;

    is_table(one) || is_table(other) || one.scope == other.scope
}
