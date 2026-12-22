use std::collections::BTreeMap;

use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::{DocumentObject, ObjectType};

/// The objects of a workbook in the order of their keys, so that every peer has
/// them in the same order.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    by_key: BTreeMap<ObjectKey, DocumentObject>,
}

impl Objects {
    #[must_use]
    pub fn object(&self, key: &ObjectKey) -> Option<&DocumentObject> {
        self.by_key.get(key)
    }

    pub fn iter(
        &self,
        scope: &ObjectScope,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &DocumentObject> {
        let first = ObjectKey {
            scope: scope.clone(),
            object_type,
            id: ObjectId::before_all(),
        };

        self.by_key
            .range(&first..)
            .take_while(move |(key, _)| key.is_in(&first.scope, object_type))
            .map(|(_, object)| object)
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = (&ObjectKey, &DocumentObject)> {
        self.by_key.iter()
    }

    /// Makes the changes without a check, and returns the changed objects as
    /// they were before.
    pub(crate) fn apply(&mut self, changes: ObjectChanges) -> ObjectChanges {
        let mut previous = ObjectChanges::default();
        for (key, object) in changes.0 {
            let original = match object {
                Some(new) => self.by_key.insert(key.clone(), new),
                None => self.by_key.remove(&key),
            };

            previous.0.insert(key, original);
        }

        previous
    }
}
