use crate::change::SheetId;
use crate::moved_cells::{AfterMove, MoveRefusal, MovedCells};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::id::ObjectScope;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;
use crate::rules;

/// What a workbook contains besides the content of its cells.
#[derive(Clone, Debug, Default)]
pub struct Document {
    objects: Objects,
}

/// What moving cells did to the objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedObjects {
    /// The changed objects as they were before.
    pub previous: ObjectChanges,
    /// What an undo has to change after it has moved the cells back.
    pub not_restored_by_moving_back: ObjectChanges,
}

impl Document {
    #[must_use]
    pub const fn objects(&self) -> &Objects {
        &self.objects
    }

    /// Makes all the changes, or none of them if the workbook would break a
    /// rule. Returns the changes that undo these, which are empty when nothing
    /// is different.
    pub fn change(&mut self, changes: ObjectChanges) -> Result<ObjectChanges, ObjectRefusal> {
        let removed = changes.iter().filter(|(_, object)| object.is_none());
        for (key, _) in removed {
            if self.objects.object(key).is_none() {
                return Err(ObjectRefusal::NotFound(key.clone()));
            }
        }

        let mut previous = self.objects.apply(changes);
        if let Err(refusal) = rules::check(&self.objects, &previous) {
            self.objects.apply(previous);
            return Err(refusal);
        }

        previous
            .0
            .retain(|key, object| self.objects.object(key) != object.as_ref());
        Ok(previous)
    }

    /// Makes the objects follow their cells, or changes nothing if one can't.
    /// Objects that keep the rules also keep them when their cells move.
    pub fn move_cells(&mut self, moved: &MovedCells<'_>) -> Result<MovedObjects, ObjectRefusal> {
        let changes = self.changes_of_move(moved)?;
        let previous = self.objects.apply(changes);

        let back = match self.changes_of_move(&moved.reversed()) {
            Ok(back) => back,
            // An edit that can't be undone isn't made.
            Err(refusal) => {
                self.objects.apply(previous);
                return Err(refusal);
            }
        };

        // Moving back can also change an object that the move left as it was.
        let changed_by_either = previous.0.keys().chain(back.0.keys());
        let not_restored = changed_by_either.filter_map(|key| {
            let object_in = |changes: &ObjectChanges| match changes.0.get(key) {
                Some(changed) => changed.clone(),
                None => self.objects.object(key).cloned(),
            };

            let original = object_in(&previous);
            (object_in(&back) != original).then(|| (key.clone(), original))
        });
        let not_restored_by_moving_back = ObjectChanges(not_restored.collect());

        Ok(MovedObjects {
            previous,
            not_restored_by_moving_back,
        })
    }

    fn changes_of_move(&self, moved: &MovedCells<'_>) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        let mut arrivals = Vec::new();

        for (scope, object) in self.objects.all() {
            match object.after_move(scope, moved) {
                AfterMove::Same => {}
                AfterMove::Changed {
                    on_own_sheet,
                    on_target_sheet,
                } => {
                    changes.0.insert(ObjectKey::of(object, scope), on_own_sheet);
                    arrivals.extend(on_target_sheet);
                }
                AfterMove::Refused(refusal) => {
                    let key = ObjectKey::of(object, scope);
                    return Err(match refusal {
                        MoveRefusal::Torn => ObjectRefusal::TearsMerge(key),
                        MoveRefusal::TooManyAreas => ObjectRefusal::TooManyAreas(key),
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
