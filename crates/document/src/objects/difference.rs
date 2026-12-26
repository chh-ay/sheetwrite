//! What turns the objects of one version of a workbook into those of another.

use std::cmp::Ordering;

use super::Objects;
use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::shared::SharedObject;

impl Objects {
    /// The changes after which these objects are those of `version`. An object that is the
    /// same in both isn't among them.
    #[must_use]
    pub fn changes_to(&self, version: &Self) -> ObjectChanges {
        let with_key = |(scope, object): (&ObjectScope, &SharedObject)| {
            (ObjectKey::of(object, scope), object.clone())
        };
        let mut now = self.all().map(with_key).peekable();
        let mut then = version.all().map(with_key).peekable();
        let mut changes = ObjectChanges::default();

        loop {
            let order = match (now.peek(), then.peek()) {
                (Some((one, _)), Some((other, _))) => one.cmp(other),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => return changes,
            };
            let held = now.next_if(|_| order.is_le());
            let wanted = then.next_if(|_| order.is_ge());

            match (held, wanted) {
                (Some((_, one)), Some((_, other))) if one == other => {}
                (_, Some((key, object))) => changes.push(key, Some(object)),
                (Some((key, _)), None) => changes.push(key, None),
                (None, None) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests;
