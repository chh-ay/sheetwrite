use crate::ids::ObjectScope;
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;

use super::workbook_key;

const COUNT_MAX: usize = 1_000;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let scope = &ObjectScope::Workbook;
    let mut changed = previous.keys(scope, ObjectType::Pivot).peekable();
    if changed.peek().is_none() {
        return Ok(());
    }

    let pivot_count = objects.iter(scope, ObjectType::Pivot).count();
    if pivot_count > COUNT_MAX {
        return Err(ObjectRefusal::TooMany(ObjectType::Pivot));
    }

    for object in changed.filter_map(|key| objects.object(key)) {
        let Some(OnDemandObject::Pivot(pivot)) = object.on_demand() else {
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
