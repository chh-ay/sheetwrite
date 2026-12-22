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
use crate::images::{Image, ImageId, ImageRefusal, Images};
use crate::moved_cells::{MoveRefusal, MovedCells, WithoutMissingSheets};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::objects::Objects;
use crate::rules;
use crate::sheet_settings::{SettingsChange, SheetSettings};
use crate::tabs::{TabChange, TabRefusal, Tabs};
#[cfg(test)]
use crate::{
    sheet_name::SheetName,
    tabs::{SheetVisibility, Tab},
};

/// The new text of a formula.
type FormulaRewrite<'c> = dyn Fn(&str) -> String + 'c;

/// What a workbook contains besides the content of its cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    tabs: Tabs,

    /// In the order of the ids, without the sheets that have the default ones.
    settings: Vec<(SheetId, SheetSettings)>,
    objects: Objects,
    images: Images,
}

/// Changes that belong together: the tabs change first, then the settings of
/// sheets, then the objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentChanges {
    pub tabs: Vec<TabChange>,
    pub settings: Vec<(SheetId, SettingsChange)>,
    pub objects: ObjectChanges,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentRefusal {
    Tab(TabRefusal),
    NoSuchSheet(SheetId),
    Object(ObjectRefusal),
}

/// What moving cells did to the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedDocument {
    /// The changed objects as they were before.
    pub previous_objects: ObjectChanges,
    /// What an undo has to change after it has moved the cells back.
    pub not_restored_by_moving_back: DocumentChanges,
}

/// As in [`MovedDocument`].
struct MovedObjects {
    previous: ObjectChanges,
    not_restored_by_moving_back: ObjectChanges,
}

impl From<ObjectChanges> for DocumentChanges {
    fn from(objects: ObjectChanges) -> Self {
        Self {
            objects,
            ..Self::default()
        }
    }
}

impl Document {
    #[cfg(test)]
    pub(crate) fn with_sheets(sheet_ids: &[&str]) -> Self {
        let add = |(place, sheet_id): (usize, &&str)| TabChange::Add {
            place,
            tab: Tab {
                sheet_id: SheetId::new(sheet_id).unwrap(),
                name: SheetName::new(sheet_id).unwrap(),
                visibility: SheetVisibility::Visible,
            },
        };

        let mut document = Self::default();
        document
            .change(DocumentChanges {
                tabs: sheet_ids.iter().enumerate().map(add).collect(),
                ..DocumentChanges::default()
            })
            .unwrap();
        document
    }

    #[must_use]
    pub const fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    /// `None` for a sheet with the default settings.
    #[must_use]
    pub fn settings(&self, sheet_id: &SheetId) -> Option<&SheetSettings> {
        let place = self.place_of_settings(sheet_id).ok()?;
        self.settings.get(place).map(|(_, settings)| settings)
    }

    #[must_use]
    pub const fn objects(&self) -> &Objects {
        &self.objects
    }

    #[must_use]
    pub const fn images(&self) -> &Images {
        &self.images
    }

    /// Not a change: there is nothing to undo, and nobody sees the image before
    /// a picture shows it.
    pub fn add_image(&mut self, id: ImageId, image: Image) -> Result<(), ImageRefusal> {
        self.images.add(id, image)
    }

    /// For saving. `is_named_by_undo` says which images an undo or a redo can
    /// bring back.
    pub fn drop_unused_images(&mut self, is_named_by_undo: impl Fn(ImageId) -> bool) {
        let shown: Vec<ImageId> = self
            .objects
            .all()
            .filter_map(|(_, object)| object.image_id())
            .collect();

        self.images
            .keep_only(|id| shown.contains(&id) || is_named_by_undo(id));
    }

    /// Makes all the changes, or none of them if the workbook would break a
    /// rule. A removed sheet takes its settings and objects along. Returns the
    /// changes that undo all of this.
    pub fn change(&mut self, changes: DocumentChanges) -> Result<DocumentChanges, DocumentRefusal> {
        let tabs = self
            .tabs
            .change(changes.tabs)
            .map_err(DocumentRefusal::Tab)?;
        let removed_sheets = self.removed_by(&tabs);

        let mut settings_undo = Vec::new();
        for sheet_id in &removed_sheets {
            if let Ok(place) = self.place_of_settings(sheet_id) {
                let (_, settings) = self.settings.remove(place);
                let restoring = settings.into_changes();
                settings_undo.extend(restoring.map(|change| (sheet_id.clone(), change)));
            }
        }

        let outcome = self
            .change_settings(changes.settings, &mut settings_undo)
            .and_then(|()| self.change_objects(changes.objects, !removed_sheets.is_empty()));

        settings_undo.reverse();
        match outcome {
            Ok(objects) => {
                // The undo removes an added sheet, and its settings with it.
                settings_undo.retain(|(sheet_id, _)| !removes(&tabs, sheet_id));
                Ok(DocumentChanges {
                    tabs,
                    settings: settings_undo,
                    objects,
                })
            }
            Err(refusal) => {
                let taken_back = self.tabs.change(tabs);
                debug_assert!(taken_back.is_ok(), "the undo of a change that was made");
                for (sheet_id, change) in settings_undo {
                    self.change_settings_of(&sheet_id, change);
                }

                Err(refusal)
            }
        }
    }

    fn removed_by(&self, undo: &[TabChange]) -> Vec<SheetId> {
        undo.iter()
            .filter_map(|change| match change {
                TabChange::Add { tab, .. } => Some(&tab.sheet_id),
                TabChange::Remove { .. }
                | TabChange::Rename { .. }
                | TabChange::Move { .. }
                | TabChange::Show { .. } => None,
            })
            .filter(|sheet_id| self.tabs.tab(sheet_id).is_none())
            .cloned()
            .collect()
    }

    /// Adds to `undo` what takes the changes back, last change last.
    fn change_settings(
        &mut self,
        changes: Vec<(SheetId, SettingsChange)>,
        undo: &mut Vec<(SheetId, SettingsChange)>,
    ) -> Result<(), DocumentRefusal> {
        for (sheet_id, change) in changes {
            if self.tabs.tab(&sheet_id).is_none() {
                return Err(DocumentRefusal::NoSuchSheet(sheet_id));
            }

            let inverse = self.change_settings_of(&sheet_id, change);
            undo.extend(inverse.map(|one| (sheet_id, one)));
        }

        Ok(())
    }

    fn change_settings_of(
        &mut self,
        sheet_id: &SheetId,
        change: SettingsChange,
    ) -> Option<SettingsChange> {
        self.with_settings_of(sheet_id, |settings| settings.change(change))
    }

    fn with_settings_of<T>(
        &mut self,
        sheet_id: &SheetId,
        edit: impl FnOnce(&mut SheetSettings) -> T,
    ) -> T {
        let place = match self.place_of_settings(sheet_id) {
            Ok(place) => place,
            Err(place) => {
                let plain = (sheet_id.clone(), SheetSettings::default());
                self.settings.insert(place, plain);
                place
            }
        };

        let (_, settings) = &mut self.settings[place];
        let outcome = edit(settings);
        if *settings == SheetSettings::default() {
            self.settings.remove(place);
        }

        outcome
    }

    /// `Err` holds the place where the sheet's settings would be.
    fn place_of_settings(&self, sheet_id: &SheetId) -> Result<usize, usize> {
        self.settings
            .binary_search_by(|(own_id, _)| own_id.cmp(sheet_id))
    }

    /// Returns the changes that undo these, which are empty when nothing is
    /// different.
    fn change_objects(
        &mut self,
        changes: ObjectChanges,
        has_removed_sheets: bool,
    ) -> Result<ObjectChanges, DocumentRefusal> {
        for (key, object) in changes.iter() {
            if object.is_none() && self.objects.object(key).is_none() {
                let refusal = ObjectRefusal::NotFound(key.clone());
                return Err(DocumentRefusal::Object(refusal));
            }

            if object.is_some() {
                self.check_sheet(&key.scope)?;
            }
        }

        let mut all_changes = changes;
        self.leave_out_missing_sheets(&mut all_changes)?;
        if has_removed_sheets {
            self.add_effects_of_removal(&mut all_changes);
        }

        let mut previous = self.objects.apply(all_changes);
        if let Err(refusal) = rules::check(&self.objects, &self.images, &previous) {
            self.objects.apply(previous);
            return Err(DocumentRefusal::Object(refusal));
        }

        previous
            .0
            .retain(|key, object| self.objects.object(key) != object.as_ref());
        Ok(previous)
    }

    fn check_sheet(&self, scope: &ObjectScope) -> Result<(), DocumentRefusal> {
        match scope {
            ObjectScope::Sheet(sheet_id) if self.tabs.tab(sheet_id).is_none() => {
                Err(DocumentRefusal::NoSuchSheet(sheet_id.clone()))
            }
            ObjectScope::Sheet(_) | ObjectScope::Workbook => Ok(()),
        }
    }

    /// The new objects point only to sheets that exist. One that has its own
    /// place on a missing sheet is refused.
    fn leave_out_missing_sheets(&self, changes: &mut ObjectChanges) -> Result<(), DocumentRefusal> {
        for object in changes.0.values_mut().flatten() {
            match object.without_missing_sheets(&self.tabs) {
                WithoutMissingSheets::Same => {}
                WithoutMissingSheets::Changed(changed) => *object = changed,
                WithoutMissingSheets::OnMissingSheet { sheet_id, .. } => {
                    return Err(DocumentRefusal::NoSuchSheet(sheet_id));
                }
            }
        }

        Ok(())
    }

    /// Objects on a removed sheet go with it, and others lose what they had
    /// there.
    fn add_effects_of_removal(&self, changes: &mut ObjectChanges) {
        for (scope, object) in self.objects.all() {
            let key = ObjectKey::of(object, scope);
            if changes.0.contains_key(&key) {
                continue;
            }

            if self.check_sheet(scope).is_err() {
                changes.0.insert(key, None);
                continue;
            }

            match object.without_missing_sheets(&self.tabs) {
                WithoutMissingSheets::Same => {}
                WithoutMissingSheets::Changed(changed) => {
                    changes.0.insert(key, Some(changed));
                }
                WithoutMissingSheets::OnMissingSheet { left, .. } => {
                    changes.0.insert(key, left);
                }
            }
        }
    }

    /// Makes objects and settings follow their cells, or changes nothing if an
    /// object can't. Objects that keep the rules also keep them when their cells
    /// move. Only a limit on their number can be passed, by a cut to another
    /// sheet.
    pub fn move_cells(
        &mut self,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedDocument, ObjectRefusal> {
        let objects = self.move_objects(moved, formulas)?;
        Ok(MovedDocument {
            previous_objects: objects.previous,
            not_restored_by_moving_back: DocumentChanges {
                tabs: Vec::new(),
                settings: self.move_settings(moved),
                objects: objects.not_restored_by_moving_back,
            },
        })
    }

    fn move_settings(&mut self, moved: &MovedCells<'_>) -> Vec<(SheetId, SettingsChange)> {
        let (sheet_id, undo) = if let Some((sheet_id, shift)) = moved.shift_on_sheet() {
            let undo = self.with_settings_of(sheet_id, |settings| settings.shift(shift));
            (sheet_id, undo)
        } else if let Some(between) = moved.cut_between_sheets() {
            let (target_id, cut) = (between.target_id, between.cut);
            let taken = self.with_settings_of(between.source_id, |settings| settings.cut(cut));
            let undo = self.with_settings_of(target_id, |settings| settings.paste(cut, taken));
            (target_id, undo)
        } else {
            // A sort leaves the settings where they are.
            return Vec::new();
        };

        undo.into_iter()
            .map(|change| (sheet_id.clone(), change))
            .collect()
    }

    fn move_objects(
        &mut self,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedObjects, ObjectRefusal> {
        let changes = self.changes_of_move(moved, formulas)?;
        let previous = self.objects.apply(changes);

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

    fn changes_of_move(
        &self,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        let mut arrivals = Vec::new();

        for (scope, object) in self.objects.all() {
            let after = pieces_after_move(object, scope, moved, formulas)
                .map_err(|refusal| refusal_of(refusal, ObjectKey::of(object, scope)))?;
            let Some(pieces) = after else {
                continue;
            };

            let mut on_own_sheet = pieces.on_own_sheet.into_iter();
            changes
                .0
                .insert(ObjectKey::of(object, scope), on_own_sheet.next());
            for piece in on_own_sheet {
                self.add_with_free_id(&mut changes, scope, piece);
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

    /// Changes the text of every formula, as the new name of a sheet, a table or a
    /// column does. Returns the changes that undo it.
    pub fn change_formulas(
        &mut self,
        change: &FormulaRewrite<'_>,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        for (scope, object) in self.objects.all() {
            if object.with_formulas(None, &mut Formula::clone).is_none() {
                continue;
            }

            let key = ObjectKey::of(object, scope);
            let after = with_new_formulas(object, None, &mut |formula| change(formula.as_str()))
                .ok_or_else(|| ObjectRefusal::FormulaTooLong(key.clone()))?;
            if after != *object {
                changes.0.insert(key, Some(after));
            }
        }

        Ok(self.objects.apply(changes))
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
        MoveRefusal::PartsCellsFromLock => ObjectRefusal::PartsCellsFromLock(key),
    }
}

fn removes(changes: &[TabChange], sheet_id: &SheetId) -> bool {
    changes.iter().any(
        |change| matches!(change, TabChange::Remove { sheet_id: removed } if removed == sheet_id),
    )
}

#[cfg(test)]
pub(crate) mod recorded_edits;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
pub(crate) mod tests;
