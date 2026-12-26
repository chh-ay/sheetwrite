use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::objects::own_name;
use crate::document::objects::own_name_key;
use crate::document::objects::Objects;

pub(super) type Named<'o> = (&'o ObjectKey, &'o DocumentObject);
type ExcludeEachOther<'f> = dyn Fn(Named<'_>, Named<'_>) -> bool + 'f;

/// Refuses a changed object of these types when another one has its name, in any
/// letter case, and the two exclude each other. Costs what has changed, not what
/// the workbook holds.
pub(super) fn check_names(
    objects: &Objects,
    previous: &ObjectChanges,
    object_types: &[ObjectType],
    exclude_each_other: &ExcludeEachOther<'_>,
) -> Result<(), ObjectRefusal> {
    let mut also_changed = None;
    for (key, _) in previous.iter() {
        if !object_types.contains(&key.object_type) {
            continue;
        }

        let Some((object, name)) = objects
            .object(key)
            .and_then(|object| Some((object, own_name(object)?)))
        else {
            continue;
        };

        for other_key in objects.named(object_types, &own_name_key(key.object_type, name)) {
            let is_in_the_way = other_key != *key
                && objects
                    .object(&other_key)
                    .is_some_and(|other| exclude_each_other((key, object), (&other_key, other)));
            if !is_in_the_way {
                continue;
            }

            // The person sees it best on one that was there before.
            if previous.get(&other_key).is_none() {
                return Err(ObjectRefusal::NameTaken(other_key));
            }

            also_changed.get_or_insert(other_key);
        }
    }

    also_changed.map_or(Ok(()), |key| Err(ObjectRefusal::NameTaken(key)))
}
