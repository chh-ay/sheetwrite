use crate::ids::ObjectScope;
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;

use super::workbook_key;

const COUNT_MAX: usize = 1_000;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let changed = previous.keys_by_scope(ObjectType::Pivot);
    if changed.is_empty() {
        return Ok(());
    }

    let pivot_count = objects
        .iter(&ObjectScope::Workbook, ObjectType::Pivot)
        .count();
    if pivot_count > COUNT_MAX {
        return Err(ObjectRefusal::TooMany(ObjectType::Pivot));
    }

    for object in changed
        .into_values()
        .flatten()
        .filter_map(|key| objects.object(key))
    {
        let DocumentObject::Pivot(pivot) = object else {
            continue;
        };

        if let Some(problem) = pivot.problem() {
            return Err(ObjectRefusal::PivotHasProblem {
                pivot: workbook_key(object),
                problem,
            });
        }
    }

    Ok(())
}
