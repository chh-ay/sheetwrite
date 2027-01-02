use std::rc::Rc;

use super::Objects;
use crate::ids::ObjectScope;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;

/// The tables and defined names of a workbook at one moment, by which formulas call something. All
/// edits between two changes of them share one list.
#[derive(Clone, Debug, Default)]
pub struct SavedNames(Rc<[(ObjectScope, SharedObject)]>);

impl SavedNames {
    pub(super) const fn has(object_type: ObjectType) -> bool {
        matches!(object_type, ObjectType::Table | ObjectType::DefinedName)
    }

    pub(super) fn of(objects: &Objects) -> Self {
        let lists = objects
            .lists
            .iter()
            .filter(|list| Self::has(list.object_type));
        let all = lists.flat_map(|list| {
            let shared = list.objects.iter().cloned();
            shared.map(|object| (list.scope.clone(), object))
        });
        Self(all.collect())
    }

    /// Whether nothing has changed in between. Equal lists can also be made anew.
    pub(crate) fn is_same_list(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&ObjectScope, &DocumentObject)> {
        self.0.iter().map(|(scope, object)| (scope, &**object))
    }
}

#[cfg(test)]
mod tests;
