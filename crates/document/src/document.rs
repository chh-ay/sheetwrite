mod moved_formulas;
mod moved_rules;
mod tables;

pub use tables::RenamedColumn;
pub use tables::RowsToRemove;
pub use tables::TypedHeaders;

use moved_formulas::{pieces_after_move, with_new_formulas};

use crate::formula::{Formula, FormulaReferences};
use crate::ids::ObjectScope;
use crate::ids::SheetId;
use crate::moved_cells::{MoveRefusal, MovedCells};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;
use crate::rules;

/// The new text of a formula.
type FormulaRewrite<'c> = dyn Fn(&str) -> String + 'c;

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
    /// The same objects as moving the cells back leaves them.
    pub after_moving_back: ObjectChanges,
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
    /// them when their cells move, except where a cut puts a table or a merge
    /// onto a table. The undo of a move is a move back with
    /// [`MovedObjects::not_restored_by_moving_back`].
    pub fn move_cells(
        &mut self,
        moved: &MovedCells<'_>,
        changes: ObjectChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedObjects, ObjectRefusal> {
        let mut previous = self.objects.apply(self.changes_of_move(moved, formulas)?);
        self.change_after_move(changes, &mut previous)?;

        let checked = rules::tables::check(&self.objects, &previous);
        let back = match checked.and_then(|()| self.changes_of_move(&moved.reversed(), formulas)) {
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

    /// Removes the objects of a sheet that goes, and breaks what points to it.
    /// Returns the changes that undo it.
    pub fn remove_sheet(
        &mut self,
        sheet_id: &SheetId,
        formulas: &dyn FormulaReferences,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let changes = self.changes_of_move(&MovedCells::remove_sheet(sheet_id), formulas)?;
        Ok(self.objects.apply(changes))
    }

    /// Changes the text of every formula, as the new name of a sheet, a table or a
    /// column does. Returns the changes that undo it.
    pub fn change_formulas(
        &mut self,
        change: &FormulaRewrite<'_>,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        for (key, object) in self.objects.all() {
            if object.with_formulas(None, &mut Formula::clone).is_none() {
                continue;
            }

            let after = with_new_formulas(object, None, &mut |formula| change(formula.as_str()))
                .ok_or_else(|| ObjectRefusal::FormulaTooLong(key.clone()))?;
            if after != *object {
                changes.0.insert(key.clone(), Some(after));
            }
        }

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

    fn changes_of_move(
        &self,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        let mut arrivals = Vec::new();

        for (key, object) in self.objects.all() {
            let after = pieces_after_move(object, &key.scope, moved, formulas);
            let Some(pieces) = after.map_err(|refusal| refusal_of(refusal, key.clone()))? else {
                continue;
            };

            let mut on_own_sheet = pieces.on_own_sheet.into_iter();
            changes.0.insert(key.clone(), on_own_sheet.next());
            for piece in on_own_sheet {
                self.add_with_free_id(&mut changes, &key.scope, piece);
            }

            arrivals.extend(pieces.on_target_sheet);
        }

        if let Some(target_sheet_id) = moved.target_sheet_id() {
            let scope = ObjectScope::Sheet(target_sheet_id.clone());
            self.make_room_for_rules(&mut changes, &scope, &arrivals, formulas)?;
            for object in arrivals {
                self.add_arrival(&mut changes, target_sheet_id, object);
            }
        }

        self.join_equal_rules(&mut changes, formulas);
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
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let key = ObjectKey::of(&arrived, &scope);
        let whole = self
            .object_after(changes, &key)
            .and_then(|other| arrived.joined_with(other));

        if let Some(object) = whole {
            changes.0.insert(key, Some(object));
        } else {
            self.add_with_free_id(changes, &scope, arrived);
        }
    }

    /// The lowest number that is free, so every peer makes the same id.
    fn add_with_free_id(
        &self,
        changes: &mut ObjectChanges,
        scope: &ObjectScope,
        added: DocumentObject,
    ) {
        let mut object = added;
        let mut key = ObjectKey::of(&object, scope);
        let own_id = key.id.clone();

        for number in 2.. {
            if self.object_after(changes, &key).is_none() {
                break;
            }

            key.id = own_id.with_number(number);
            object.set_id(key.id.clone());
        }

        changes.0.insert(key, Some(object));
    }

    fn object_after<'d>(
        &'d self,
        changes: &'d ObjectChanges,
        key: &ObjectKey,
    ) -> Option<&'d DocumentObject> {
        match changes.0.get(key) {
            Some(changed) => changed.as_ref(),
            None => self.objects.object(key),
        }
    }
}

const fn refusal_of(refusal: MoveRefusal, key: ObjectKey) -> ObjectRefusal {
    match refusal {
        MoveRefusal::Torn => ObjectRefusal::TearsMerge(key),
        MoveRefusal::TearsTable => ObjectRefusal::TearsTable(key),
        MoveRefusal::RemovesTableHeader => ObjectRefusal::RemovesTableHeader(key),
        MoveRefusal::RemovesTableRows => ObjectRefusal::RemovesTableRows(key),
        MoveRefusal::TooManyAreas => ObjectRefusal::TooManyAreas(key),
        MoveRefusal::FormulaTooLong => ObjectRefusal::FormulaTooLong(key),
    }
}

#[cfg(test)]
pub(crate) mod recorded_edits;
#[cfg(test)]
mod tests;
