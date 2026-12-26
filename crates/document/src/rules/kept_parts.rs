use crate::contents::Contents;
use crate::ids::ObjectScope;
use crate::kept_part::{KeptPart, KeptPlace, PartOwner};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;
use crate::on_demand_object::FromFile;

pub(super) fn check(
    objects: &Objects,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    for (key, _) in previous.iter() {
        let Some(kept) = objects.object(key).and_then(DocumentObject::from_file) else {
            continue;
        };

        let piece = kept.piece();
        let is_whole = match kept {
            FromFile::Part(part) => hangs_on(part, &key.scope) && piece.is_whole(Some(&part.name)),
            FromFile::Frame(_) | FromFile::Original(_) => piece.is_whole(None),
        };
        if !is_whole {
            return Err(ObjectRefusal::KeptPartIsDamaged(key.clone()));
        }

        if !piece.content_ids().all(|id| contents.get(id).is_some()) {
            return Err(ObjectRefusal::ContentNotFound(key.clone()));
        }
    }

    Ok(())
}

const fn hangs_on(part: &KeptPart, scope: &ObjectScope) -> bool {
    match part.place {
        KeptPlace::Owner(PartOwner::File | PartOwner::Workbook) => {
            matches!(scope, ObjectScope::Workbook)
        }
        KeptPlace::Owner(PartOwner::Sheet) | KeptPlace::Table(_) => {
            matches!(scope, ObjectScope::Sheet(_))
        }
    }
}
