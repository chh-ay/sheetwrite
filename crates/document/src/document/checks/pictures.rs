use crate::document::object::change::ObjectChanges;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::objects::Objects;
use crate::drawing::images::Images;

/// The image of a picture is there before the picture.
pub(super) fn check(
    objects: &Objects,
    images: &Images,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    let mut changed = previous.iter().map(|(key, _)| key);
    let without_image = changed.find(|key| {
        let image_id = objects.object(key).and_then(DocumentObject::image_id);
        image_id.is_some_and(|id| images.get(id).is_none())
    });

    without_image.map_or(Ok(()), |key| Err(ObjectRefusal::ImageNotFound(key.clone())))
}
