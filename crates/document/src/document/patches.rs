//! Changes of some fields of an object, beside the changes of whole ones.

use super::{Document, DocumentRefusal};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::refusal::ObjectRefusal;

pub(super) struct PatchedObjects {
    /// With each patched object as it is afterwards.
    pub(super) changes: ObjectChanges,
    pub(super) keys: Vec<ObjectKey>,
}

impl Document {
    /// A patch meets the object as it is now, or as the same set of changes puts it.
    pub(super) fn with_patched_objects(
        &self,
        changes: ObjectChanges,
        patches: Vec<ObjectPatch>,
    ) -> Result<PatchedObjects, DocumentRefusal> {
        let mut patched = PatchedObjects {
            changes,
            keys: Vec::with_capacity(patches.len()),
        };

        for patch in patches {
            let key = patch.key();
            let is_put = patched.changes.get(&key).is_some();
            let before = self
                .object_after(&patched.changes, &key)
                .ok_or_else(|| ObjectRefusal::NotFound(key.clone()))?;
            // The key names the type, so only a list that is full can be in the way.
            let after = patch
                .applied_to(before)
                .ok_or_else(|| ObjectRefusal::TooManyEntries(key.clone()))?;

            patched.changes.insert(key.clone(), Some(after.into()));
            if !is_put {
                patched.keys.push(key);
            }
        }

        Ok(patched)
    }

    /// Takes the patched objects out of an undo that has them whole, so that it leaves
    /// alone what somebody else changes in them later.
    pub(super) fn patches_back(
        &self,
        undo: &mut ObjectChanges,
        patched_keys: Vec<ObjectKey>,
    ) -> Vec<ObjectPatch> {
        let mut patches = Vec::with_capacity(patched_keys.len());
        for key in patched_keys {
            let replaced = undo.get(&key).cloned().flatten();
            let Some((before, now)) = replaced.zip(self.objects.shared(&key)) else {
                continue;
            };
            let Some(changed) = before.fields_unlike(now) else {
                continue;
            };

            undo.remove(&key);
            if !changed.is_empty() {
                patches.push(ObjectPatch::new(key.scope, before, changed));
            }
        }

        patches
    }
}

#[cfg(test)]
mod tests;
