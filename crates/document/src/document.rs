use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::change::SheetId;
use crate::merge::Merge;
use crate::moved_cells::{AfterMove, MovedCells};
use crate::note::Note;
use crate::object::{DocumentObject, ObjectType};
use crate::object_change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object_id::{ObjectId, ObjectScope};

/// What a workbook contains besides the content of its cells. Its objects are
/// in the order of their ids, so that every peer has them in the same order.
#[derive(Clone, Debug, Default)]
pub struct Document {
    objects: BTreeMap<ScopeAndType, ObjectsById>,
}

type ScopeAndType = (ObjectScope, ObjectType);
type ObjectsById = BTreeMap<ObjectId, DocumentObject>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectRefusal {
    NotFound(ObjectKey),
    OverlapsMerge(ObjectKey),
    /// The edit would move only a part of the merge.
    TearsMerge(ObjectKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovePlan {
    pub changes: ObjectChanges,
    /// What an undo still has to put back after it has moved the cells back.
    pub not_restored_by_moving_back: ObjectChanges,
}

impl Document {
    pub fn objects(
        &self,
        scope: &ObjectScope,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &DocumentObject> {
        let by_id = self.objects.get(&(scope.clone(), object_type));
        by_id.into_iter().flat_map(BTreeMap::values)
    }

    #[must_use]
    pub fn object(&self, key: &ObjectKey) -> Option<&DocumentObject> {
        let by_id = self.objects.get(&(key.scope.clone(), key.object_type))?;
        by_id.get(&key.id)
    }

    /// What the changes, made one after the other, do together. It is worked out
    /// before anything changes, so a refusal leaves no trace.
    pub fn plan_changes(&self, changes: Vec<ObjectChange>) -> Result<ObjectChanges, ObjectRefusal> {
        let mut planned = ObjectChanges::default();
        let mut trial = Cow::Borrowed(self);
        let mut remaining = changes.into_iter().peekable();
        while let Some(change) = remaining.next() {
            let step = trial.plan_change(change)?;
            if remaining.peek().is_some() {
                trial.to_mut().apply(step.clone());
            }

            planned.0.extend(step.0);
        }

        planned
            .0
            .retain(|key, object| self.object(key) != object.as_ref());
        Ok(planned)
    }

    fn plan_change(&self, change: ObjectChange) -> Result<ObjectChanges, ObjectRefusal> {
        match change {
            ObjectChange::Remove(key) if self.object(&key).is_none() => {
                Err(ObjectRefusal::NotFound(key))
            }
            ObjectChange::Remove(key) => Ok(ObjectChanges(BTreeMap::from([(key, None)]))),
            ObjectChange::Put { scope, object } => {
                let mut changes = match &object {
                    DocumentObject::Note(note) => self.without_note_on_the_same_cell(&scope, note),
                    DocumentObject::Merge(merge) => self.check_overlap(&scope, merge)?,
                    DocumentObject::Link(_) | DocumentObject::ProtectedRange(_) => {
                        ObjectChanges::default()
                    }
                };
                changes
                    .0
                    .insert(ObjectKey::of(&object, &scope), Some(object));

                Ok(changes)
            }
        }
    }

    fn without_note_on_the_same_cell(&self, scope: &ObjectScope, note: &Note) -> ObjectChanges {
        let replaced = self.objects(scope, ObjectType::Note).filter(|other| {
            matches!(other, DocumentObject::Note(on) if on.cell == note.cell && on.id != note.id)
        });

        ObjectChanges(
            replaced
                .map(|other| (ObjectKey::of(other, scope), None))
                .collect(),
        )
    }

    fn check_overlap(
        &self,
        scope: &ObjectScope,
        merge: &Merge,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let area = merge.area.area();
        let overlapped = self.objects(scope, ObjectType::Merge).find(|other| {
            matches!(other, DocumentObject::Merge(on)
                if on.id != merge.id && on.area.area().intersects(area))
        });

        overlapped.map_or_else(
            || Ok(ObjectChanges::default()),
            |other| Err(ObjectRefusal::OverlapsMerge(ObjectKey::of(other, scope))),
        )
    }

    /// What moving cells does to every object, also worked out before anything
    /// changes.
    pub fn plan_moved_cells(&self, moved: &MovedCells<'_>) -> Result<MovePlan, ObjectRefusal> {
        let changes = self.changes_of_move(moved)?;
        let mut trial = Cow::Borrowed(self);
        let mut keys: Vec<_> = changes.0.keys().cloned().collect();
        if !changes.is_empty() {
            trial.to_mut().apply(changes.clone());
        }

        // Cells that were moved whole also move back whole. If a merge were
        // torn after all, every changed object would be put back.
        let back = trial.changes_of_move(&moved.reversed()).unwrap_or_default();
        // Moving back can change an object that the move itself left as it was.
        if !back.is_empty() {
            keys.extend(back.0.keys().cloned());
            trial.to_mut().apply(back);
        }

        let not_restored = keys.into_iter().filter_map(|key| {
            let original = self.object(&key);
            (trial.object(&key) != original).then(|| (key, original.cloned()))
        });

        Ok(MovePlan {
            changes,
            not_restored_by_moving_back: ObjectChanges(not_restored.collect()),
        })
    }

    /// Returns the changes that undo these.
    pub fn apply(&mut self, changes: ObjectChanges) -> ObjectChanges {
        let undo = changes.0.into_iter().map(|(key, object)| {
            let by_id = self
                .objects
                .entry((key.scope.clone(), key.object_type))
                .or_default();
            let original = match object {
                Some(new) => by_id.insert(key.id.clone(), new),
                None => by_id.remove(&key.id),
            };

            (key, original)
        });

        ObjectChanges(undo.collect())
    }

    fn changes_of_move(&self, moved: &MovedCells<'_>) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        let mut arrivals = Vec::new();
        let objects = self
            .objects
            .iter()
            .flat_map(|((scope, _), by_id)| by_id.values().map(move |object| (scope, object)));

        for (scope, object) in objects {
            match object.after_move(scope, moved) {
                AfterMove::Same => {}
                AfterMove::Changed {
                    on_own_sheet,
                    on_target_sheet,
                } => {
                    changes.0.insert(ObjectKey::of(object, scope), on_own_sheet);
                    arrivals.extend(on_target_sheet);
                }
                AfterMove::Refused => {
                    return Err(ObjectRefusal::TearsMerge(ObjectKey::of(object, scope)));
                }
            }
        }

        if let Some(target_sheet_id) = moved.target_sheet_id() {
            for object in arrivals {
                self.add_arrival(&mut changes, target_sheet_id, object);
            }
        }

        Ok(changes)
    }

    /// An object keeps its id on the sheet it was cut to, unless another one
    /// has it there. Two parts of one object become one again.
    fn add_arrival(
        &self,
        changes: &mut ObjectChanges,
        sheet_id: &SheetId,
        arrived: DocumentObject,
    ) {
        let mut object = arrived;
        let mut key = ObjectKey::of(&object, &ObjectScope::Sheet(sheet_id.clone()));
        let own_id = key.id.clone();

        for number in 2.. {
            let there = match changes.0.get(&key) {
                Some(changed) => changed.as_ref(),
                None => self.object(&key),
            };

            let Some(other) = there else { break };
            if let Some(whole) = object.joined_with(other) {
                object = whole;
                break;
            }

            key.id = own_id.with_number(number);
            object.set_id(key.id.clone());
        }

        changes.0.insert(key, Some(object));
    }
}

#[cfg(test)]
mod tests;
