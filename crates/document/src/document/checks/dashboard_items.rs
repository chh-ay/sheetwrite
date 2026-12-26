use super::other_than_changed;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::objects::Objects;
use crate::document::on_demand_object::OnDemandObject;
use crate::drawing::dashboard_item::DashboardItem;

const COUNT_ON_SHEET_MAX: usize = 64;

pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for scope in previous.scopes(ObjectType::DashboardItem) {
        let items: Vec<_> = objects
            .iter(scope, ObjectType::DashboardItem)
            .filter_map(as_item)
            .collect();
        if items.len() > COUNT_ON_SHEET_MAX {
            return Err(ObjectRefusal::TooMany(ObjectType::DashboardItem));
        }

        // So few that comparing each pair costs less than an index.
        let overlap = items.iter().enumerate().find_map(|(position, item)| {
            let later = items.iter().skip(position + 1);
            let other = later
                .copied()
                .find(|other| item.grid_box.overlaps(other.grid_box))?;

            Some((*item, other))
        });

        if let Some((one, other)) = overlap {
            let key = |item: &DashboardItem| ObjectKey {
                scope: scope.clone(),
                object_type: ObjectType::DashboardItem,
                id: item.id.clone(),
            };
            let in_the_way = other_than_changed(previous, key(one), key(other));

            return Err(ObjectRefusal::OverlapsDashboardItem(in_the_way));
        }
    }

    Ok(())
}

fn as_item(object: &DocumentObject) -> Option<&DashboardItem> {
    let Some(OnDemandObject::DashboardItem(item)) = object.on_demand() else {
        return None;
    };

    Some(item)
}
