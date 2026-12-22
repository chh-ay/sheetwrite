use std::collections::BTreeMap;

use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::{DocumentObject, ObjectType};

/// The objects of a workbook in the order of their ids, so that every peer has
/// them in the same order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Objects {
    by_scope_and_type: BTreeMap<ScopeAndType, ObjectsById>,
}

type ScopeAndType = (ObjectScope, ObjectType);
type ObjectsById = BTreeMap<ObjectId, DocumentObject>;

impl Objects {
    #[must_use]
    pub fn object(&self, key: &ObjectKey) -> Option<&DocumentObject> {
        let scope_and_type = (key.scope.clone(), key.object_type);
        let by_id = self.by_scope_and_type.get(&scope_and_type)?;

        by_id.get(&key.id)
    }

    pub fn iter(
        &self,
        scope: &ObjectScope,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &DocumentObject> {
        let by_id = self.by_scope_and_type.get(&(scope.clone(), object_type));
        by_id.into_iter().flat_map(BTreeMap::values)
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = (&ObjectScope, &DocumentObject)> {
        self.by_scope_and_type
            .iter()
            .flat_map(|((scope, _), by_id)| by_id.values().map(move |object| (scope, object)))
    }

    /// Those of one sheet come together.
    pub(crate) fn of_types<'o>(
        &'o self,
        object_types: &'o [ObjectType],
    ) -> impl Iterator<Item = (&'o ObjectScope, &'o DocumentObject)> {
        self.by_scope_and_type
            .iter()
            .filter(|((_, object_type), _)| object_types.contains(object_type))
            .flat_map(|((scope, _), by_id)| by_id.values().map(move |object| (scope, object)))
    }

    /// Makes the changes without a check, and returns the changed objects as
    /// they were before.
    pub(crate) fn apply(&mut self, changes: ObjectChanges) -> ObjectChanges {
        let replace = changes.0.into_iter().map(|(key, object)| {
            let scope_and_type = (key.scope.clone(), key.object_type);
            let by_id = self.by_scope_and_type.entry(scope_and_type).or_default();

            let original = match object {
                Some(new) => by_id.insert(key.id.clone(), new),
                None => by_id.remove(&key.id),
            };

            (key, original)
        });
        let previous = ObjectChanges(replace.collect());

        // Equal objects are equal `Objects`, whatever was there before.
        self.by_scope_and_type.retain(|_, by_id| !by_id.is_empty());
        previous
    }
}
