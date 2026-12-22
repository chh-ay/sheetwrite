use super::names::{check_names, folded, NamedObject};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;

/// The views of a sheet have different names.
pub(super) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    for scope in previous.keys_by_scope(ObjectType::NamedView).into_keys() {
        let mut named = Vec::new();
        for object in objects.iter(scope, ObjectType::NamedView) {
            if let DocumentObject::NamedView(view) = object {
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
