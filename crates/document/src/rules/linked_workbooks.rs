use super::names::check_names;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;
use crate::repeats::first_repeat;
use crate::tabs::Tabs;

const COUNT_MAX: usize = 65_536;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    if objects.count(&ObjectScope::Workbook, ObjectType::LinkedWorkbook) > COUNT_MAX {
        return Err(ObjectRefusal::TooMany(ObjectType::LinkedWorkbook));
    }

    check_names(objects, previous, &[ObjectType::LinkedWorkbook], &|_, _| {
        true
    })
}

/// The id of a linked sheet that a tab or another linked sheet has, too. The
/// engine finds both kinds of sheets by their id.
#[inline(never)]
pub(crate) fn linked_sheet_id_in_use(objects: &Objects, tabs: &Tabs) -> Option<SheetId> {
    let linked: Vec<&SheetId> = objects
        .iter(&ObjectScope::Workbook, ObjectType::LinkedWorkbook)
        .filter_map(|object| {
            if let Some(OnDemandObject::LinkedWorkbook(workbook)) = object.on_demand() {
                Some(workbook.sheets.as_slice())
            } else {
                None
            }
        })
        .flatten()
        .map(|sheet| &sheet.id)
        .collect();
    let tab_ids = tabs.as_slice().iter().map(|tab| &tab.sheet_id);
    let all: Vec<&SheetId> = linked.into_iter().chain(tab_ids).collect();

    first_repeat(all.len(), &|one, other| all[one].cmp(all[other])).map(|(one, _)| all[one].clone())
}

#[cfg(test)]
mod tests;
