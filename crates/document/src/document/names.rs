use sheetwrite_base::name_key;

use super::Document;
use crate::defined_name::{DefinedName, NameNotes, NameTarget, NameText};
use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::{ObjectChange, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;

impl Document {
    /// The name that is defined in this scope itself, in any letter case.
    #[must_use]
    pub fn own_name(&self, scope: &ObjectScope, name: &str) -> Option<&DefinedName> {
        let key = self
            .objects
            .named(&[ObjectType::DefinedName], &name_key(name))
            .find(|key| key.scope == *scope)?;

        if let DocumentObject::DefinedName(defined) = self.objects.object(&key)? {
            Some(defined)
        } else {
            None
        }
    }

    /// The change that has the name stand for `target`, whether it is there already
    /// or not. Only a new one takes the notes.
    #[must_use]
    pub fn name_change(
        &self,
        scope: &ObjectScope,
        name: NameText,
        target: NameTarget,
        NameNotes { comment, is_hidden }: NameNotes,
    ) -> ObjectChange {
        let defined = match self.own_name(scope, name.as_str()) {
            Some(own) => DefinedName {
                name,
                target,
                ..own.clone()
            },
            None => DefinedName {
                id: self.free_name_id(scope, &name),
                name,
                target,
                comment,
                is_hidden,
            },
        };

        ObjectChange::Put {
            scope: scope.clone(),
            object: DocumentObject::DefinedName(defined),
        }
    }

    fn free_name_id(&self, scope: &ObjectScope, name: &NameText) -> ObjectId {
        ObjectId::of_name(name.as_str()).first_free(|id| {
            let key = ObjectKey {
                scope: scope.clone(),
                object_type: ObjectType::DefinedName,
                id: id.clone(),
            };

            self.objects.object(&key).is_some()
        })
    }
}
