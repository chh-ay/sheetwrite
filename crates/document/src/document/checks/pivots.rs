use crate::document::ids::ObjectScope;
use crate::document::object::change::ObjectChanges;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;
use crate::document::on_demand_object::OnDemandObject;

use super::workbook_key;

const COUNT_MAX: usize = 1_000;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    let scope = &ObjectScope::Workbook;
    let mut changed = previous.keys(scope, ObjectType::Pivot).peekable();
    if changed.peek().is_none() {
        return Ok(());
    }

    if objects.count(scope, ObjectType::Pivot) > COUNT_MAX {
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
