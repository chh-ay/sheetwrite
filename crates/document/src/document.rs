use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::change::SheetId;
use crate::moved_cells::{AfterMove, MovedCells};
use crate::sheet_object::{SheetObject, SheetObjectType};
use crate::sheet_object_id::SheetObjectId;

/// What a workbook contains besides the content of its cells. Its objects are
/// in the order of their ids, so that every peer has them in the same order.
#[derive(Clone, Debug, Default)]
pub struct Document {
    objects: BTreeMap<SheetAndType, ObjectsById>,
}

type SheetAndType = (SheetId, SheetObjectType);
type ObjectsById = BTreeMap<SheetObjectId, SheetObject>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SheetObjectKey {
    pub sheet_id: SheetId,
    pub object_type: SheetObjectType,
    pub id: SheetObjectId,
}

impl SheetObjectKey {
    fn of(object: &SheetObject, sheet_id: &SheetId) -> Self {
        Self {
            sheet_id: sheet_id.clone(),
            object_type: object.object_type(),
            id: object.id().clone(),
        }
    }
}

/// Objects as they are afterwards; `None` for one that goes. They change
/// together, so two notes can trade places.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectChanges(BTreeMap<SheetObjectKey, Option<SheetObject>>);

impl ObjectChanges {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&SheetObjectKey, Option<&SheetObject>)> {
        self.0.iter().map(|(key, object)| (key, object.as_ref()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectRefusal {
    NotFound(SheetObjectKey),
    OverlapsMerge(SheetObjectKey),
    /// The edit would move only a part of the merge.
    TearsMerge(SheetObjectKey),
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
        sheet_id: &SheetId,
        object_type: SheetObjectType,
    ) -> impl Iterator<Item = &SheetObject> {
        let by_id = self.objects.get(&(sheet_id.clone(), object_type));
        by_id.into_iter().flat_map(BTreeMap::values)
    }

    #[must_use]
    pub fn object(&self, key: &SheetObjectKey) -> Option<&SheetObject> {
        let by_id = self.objects.get(&(key.sheet_id.clone(), key.object_type))?;
        by_id.get(&key.id)
    }

    /// Puts `object` on the sheet, in place of the one with its id. A note also
    /// replaces the one on its cell.
    pub fn plan_put(
        &self,
        sheet_id: &SheetId,
        object: SheetObject,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let key = SheetObjectKey::of(&object, sheet_id);
        let mut changes = ObjectChanges::default();
        if self.object(&key) == Some(&object) {
            return Ok(changes);
        }

        let mut others = self
            .objects(sheet_id, key.object_type)
            .filter(|other| *other.id() != key.id);
        match &object {
            SheetObject::Note(note) => {
                let on_its_cell = others
                    .filter(|other| matches!(other, SheetObject::Note(on) if on.cell == note.cell));
                let removed = on_its_cell.map(|other| (SheetObjectKey::of(other, sheet_id), None));
                changes.0.extend(removed);
            }
            SheetObject::Merge(merge) => {
                let area = merge.area.area();
                let overlapped = others.find(
                |other| matches!(other, SheetObject::Merge(on) if on.area.area().intersects(area)),
            );
                if let Some(other) = overlapped {
                    let other_key = SheetObjectKey::of(other, sheet_id);
                    return Err(ObjectRefusal::OverlapsMerge(other_key));
                }
            }
            SheetObject::Link(_) | SheetObject::ProtectedRange(_) => {}
        }

        changes.0.insert(key, Some(object));
        Ok(changes)
    }

    pub fn plan_remove(&self, key: SheetObjectKey) -> Result<ObjectChanges, ObjectRefusal> {
        if self.object(&key).is_none() {
            return Err(ObjectRefusal::NotFound(key));
        }

        Ok(ObjectChanges(BTreeMap::from([(key, None)])))
    }

    /// What moving cells does to every object, worked out before anything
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
                .entry((key.sheet_id.clone(), key.object_type))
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
        let objects = self.objects.iter().flat_map(|((sheet_id, _), by_id)| {
            by_id.values().map(move |object| (sheet_id, object))
        });

        for (sheet_id, object) in objects {
            match object.after_move(sheet_id, moved) {
                AfterMove::Same => {}
                AfterMove::Changed {
                    on_own_sheet,
                    on_target_sheet,
                } => {
                    let key = SheetObjectKey::of(object, sheet_id);
                    changes.0.insert(key, on_own_sheet);
                    arrivals.extend(on_target_sheet);
                }
                AfterMove::Refused => {
                    let key = SheetObjectKey::of(object, sheet_id);
                    return Err(ObjectRefusal::TearsMerge(key));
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
    fn add_arrival(&self, changes: &mut ObjectChanges, sheet_id: &SheetId, arrived: SheetObject) {
        let mut object = arrived;
        let mut key = SheetObjectKey::of(&object, sheet_id);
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
