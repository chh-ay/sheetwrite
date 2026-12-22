use std::collections::BTreeMap;

use super::other_than_changed;
use crate::object_change::ObjectChanges;
use crate::object_id::ObjectKey;
use crate::object_refusal::ObjectRefusal;

/// Names that differ only in case are the same name.
pub(super) fn folded(name: &str) -> String {
    name.to_lowercase()
}

pub(super) struct NamesInUse<'c, Name> {
    changed: &'c ObjectChanges,
    users: BTreeMap<Name, ObjectKey>,
}

impl<'c, Name: Ord> NamesInUse<'c, Name> {
    pub(super) const fn new(changed: &'c ObjectChanges) -> Self {
        Self {
            changed,
            users: BTreeMap::new(),
        }
    }

    pub(super) fn add(&mut self, name: Name, user: ObjectKey) -> Result<(), ObjectRefusal> {
        self.check_free(&name, &user)?;
        self.users.insert(name, user);
        Ok(())
    }

    pub(super) fn check_free(&self, name: &Name, user: &ObjectKey) -> Result<(), ObjectRefusal> {
        let Some(other) = self.users.get(name) else {
            return Ok(());
        };

        Err(ObjectRefusal::NameTaken(other_than_changed(
            self.changed,
            other.clone(),
            user.clone(),
        )))
    }
}
