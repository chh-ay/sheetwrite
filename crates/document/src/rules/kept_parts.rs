use crate::contents::Contents;
use crate::ids::ObjectScope;
use crate::kept_part::{KeptPart, KeptPlace, PartOwner};
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;
use crate::on_demand_object::OnDemandObject;

pub(super) fn check(
    objects: &Objects,
    contents: &Contents,
    previous: &ObjectChanges,
) -> Result<(), ObjectRefusal> {
    for (key, _) in previous.iter() {
        let object = objects.object(key).and_then(DocumentObject::on_demand);
        let Some(OnDemandObject::KeptPart(part)) = object else {
            continue;
        };

        if !hangs_on(part, &key.scope) || !part.piece.is_whole(Some(&part.name)) {
            return Err(ObjectRefusal::KeptPartIsDamaged(key.clone()));
        }

        let has_all = part
            .piece
            .content_ids()
            .all(|id| contents.get(id).is_some());
        if !has_all {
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
