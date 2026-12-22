use sheetwrite_base::Area;

use crate::ids::ObjectScope;
use crate::ids::SheetId;
use crate::moved_cells::{AfterMove, MoveRefusal, MovedCells};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::{DocumentObject, ObjectType};
use crate::objects::Objects;
use crate::rules;

/// What a workbook contains besides the content of its cells.
#[derive(Clone, Debug, Default)]
pub struct Document {
    objects: Objects,
}

/// What moving cells did to the objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovedObjects {
    /// The changed objects as they were before.
    pub previous: ObjectChanges,
    /// What an undo has to change after it has moved the cells back.
    pub not_restored_by_moving_back: ObjectChanges,
    /// The same objects as moving the cells back leaves them. One that the edit
    /// also changed without moving cells is here as it is now.
    pub after_moving_back: ObjectChanges,
}

impl MovedObjects {
    /// The same edit also changed objects without moving cells, which `undo`
    /// takes back.
    pub fn add_unmoved(&mut self, undo: ObjectChanges, now: &Objects) {
        for (key, object) in undo.0 {
            self.after_moving_back
                .0
                .insert(key.clone(), now.object(&key).cloned());
            let original = self.previous.0.entry(key.clone()).or_insert(object);
            self.not_restored_by_moving_back
                .0
                .insert(key, original.clone());
        }
    }
}

impl Document {
    #[must_use]
    pub const fn objects(&self) -> &Objects {
        &self.objects
    }

    /// Makes all the changes, or none of them if the workbook would break a
    /// rule. Returns the changes that undo these, which are empty when nothing
    /// is different. Changes that belong together should come in one set: each
    /// call compares them with every merge and note of their sheet.
    pub fn change(&mut self, changes: ObjectChanges) -> Result<ObjectChanges, ObjectRefusal> {
        let mut previous = ObjectChanges::default();
        self.change_after_move(changes, &mut previous)?;

        previous
            .0
            .retain(|key, object| self.objects.object(key) != object.as_ref());
        Ok(previous)
    }

    /// Makes the objects follow their cells and then makes the changes, or does
    /// nothing if either can't be done. Objects that keep the rules also keep
    /// them when their cells move. The undo of a move is a move back with
    /// [`MovedObjects::not_restored_by_moving_back`].
    pub fn move_cells(
        &mut self,
        moved: &MovedCells<'_>,
        changes: ObjectChanges,
    ) -> Result<MovedObjects, ObjectRefusal> {
        let mut previous = self.objects.apply(self.changes_of_move(moved)?);
        self.change_after_move(changes, &mut previous)?;

        let back = match self.changes_of_move(&moved.reversed()) {
            Ok(back) => back,
            // An edit that can't be undone isn't made.
            Err(refusal) => {
                self.objects.apply(previous);
                return Err(refusal);
            }
        };

        // Moving back can also change an object that the move left as it was.
        let mut not_restored_by_moving_back = ObjectChanges::default();
        let mut after_moving_back = ObjectChanges::default();
        for key in previous.0.keys().chain(back.0.keys()) {
            let object_in = |changes: &ObjectChanges| match changes.0.get(key) {
                Some(changed) => changed.clone(),
                None => self.objects.object(key).cloned(),
            };

            let (original, returned) = (object_in(&previous), object_in(&back));
            if returned != original {
                not_restored_by_moving_back.0.insert(key.clone(), original);
                after_moving_back.0.insert(key.clone(), returned);
            }
        }

        Ok(MovedObjects {
            previous,
            not_restored_by_moving_back,
            after_moving_back,
        })
    }

    /// Tells the objects that cells got new content, also when it is the same as
    /// before. Returns the changes that undo it. A sheet without such objects
    /// costs one lookup.
    pub fn cells_written(&mut self, sheet_id: &SheetId, written: &[Area]) -> ObjectChanges {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let changed = self
            .objects
            .iter(&scope, ObjectType::IgnoredWarnings)
            .filter_map(|object| {
                let DocumentObject::IgnoredWarnings(ignored) = object else {
                    return None;
                };

                if !written.iter().any(|cells| ignored.touches(*cells)) {
                    return None;
                }

                let after = ignored.after_writing(written);
                let key = ObjectKey::of(object, &scope);
                Some((key, after.map(DocumentObject::IgnoredWarnings)))
            });

        let changes = ObjectChanges(changed.collect());
        self.objects.apply(changes)
    }

    /// Whether [`Self::cells_written`] has anything to change on the sheet.
    #[must_use]
    pub fn ignores_warnings(&self, sheet_id: &SheetId) -> bool {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        self.objects
            .iter(&scope, ObjectType::IgnoredWarnings)
            .next()
            .is_some()
    }

    /// Removes the objects of a sheet that goes, and breaks what points to it.
    /// Returns the changes that undo it.
    pub fn remove_sheet(&mut self, sheet_id: &SheetId) -> Result<ObjectChanges, ObjectRefusal> {
        let changes = self.changes_of_move(&MovedCells::remove_sheet(sheet_id))?;
        Ok(self.objects.apply(changes))
    }

    /// Puts the objects back after [`Self::move_cells`], when the cells couldn't
    /// move after all.
    pub fn take_back(&mut self, moved: MovedObjects) {
        self.objects.apply(moved.previous);
    }

    /// Adds the changed objects to `previous`, as they were before the move. If
    /// the changes are refused, all of `previous` is taken back.
    fn change_after_move(
        &mut self,
        changes: ObjectChanges,
        previous: &mut ObjectChanges,
    ) -> Result<(), ObjectRefusal> {
        let missing = changes
            .iter()
            .find(|(key, object)| object.is_none() && self.objects.object(key).is_none())
            .map(|(key, _)| ObjectRefusal::NotFound(key.clone()));

        let refusal = missing.or_else(|| {
            let replaced = self.objects.apply(changes);
            let broken_rule = rules::check(&self.objects, &replaced).err();
            for (key, object) in replaced.0 {
                previous.0.entry(key).or_insert(object);
            }

            broken_rule
        });

        refusal.map_or(Ok(()), |reason| {
            self.objects.apply(std::mem::take(previous));
            Err(reason)
        })
    }

    fn changes_of_move(&self, moved: &MovedCells<'_>) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        let mut arrivals = Vec::new();

        for (key, object) in self.objects.all() {
            match object.after_move(&key.scope, moved) {
                AfterMove::Same => {}
                AfterMove::Changed {
                    on_own_sheet,
                    on_target_sheet,
                } => {
                    changes.0.insert(key.clone(), on_own_sheet);
                    arrivals.extend(on_target_sheet);
                }
                AfterMove::Refused(refusal) => {
                    return Err(match refusal {
                        MoveRefusal::Torn => ObjectRefusal::TearsMerge(key.clone()),
                        MoveRefusal::TooManyAreas => ObjectRefusal::TooManyAreas(key.clone()),
                    });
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
                None => self.objects.object(&key),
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
