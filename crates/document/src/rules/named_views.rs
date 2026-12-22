use super::names::{check_names, folded, NamedObject};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object_type::ObjectType;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;

/// The views of a sheet have different names.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for scope in previous.scopes(ObjectType::NamedView) {
        let mut named = Vec::new();
        for object in objects.iter(scope, ObjectType::NamedView) {
            if let Some(OnDemandObject::NamedView(view)) = object.on_demand() {
                named.push(NamedObject {
                    table_id: None,
                    name: folded(view.name.as_str()),
                    scope,
                    object,
                });
            }
        }

        check_names(&named, previous)?;
    }

    Ok(())
}
