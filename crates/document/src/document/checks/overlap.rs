use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object_type::ObjectType;
use crate::document::objects::for_each_area;
use crate::document::objects::Objects;

/// The object that is on some cells of a changed one of the same type.
pub(super) fn object_in_the_way(
    objects: &Objects,
    previous: &ObjectChanges,
    object_type: ObjectType,
) -> Option<ObjectKey> {
    let changed = previous
        .iter()
        .map(|(key, _)| key)
        .filter(|key| key.object_type == object_type);

    let mut in_the_way = Vec::new();
    for key in changed {
        let Some(object) = objects.object(key) else {
            continue;
        };

        for_each_area(object, &mut |area| {
            let others = objects.meeting(&key.scope, object_type, &[area]);
            in_the_way.extend(
                others
                    .into_iter()
                    .map(|object| ObjectKey::of(object, &key.scope))
                    .find(|other| other != key),
            );
        });
        // The person sees it best on one that was there before.
        if let Some(unchanged) = in_the_way
            .iter()
            .find(|other| previous.get(other).is_none())
        {
            return Some(unchanged.clone());
        }
    }

    in_the_way.into_iter().next()
}
