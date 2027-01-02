mod all_names;
mod beside_others;
mod changes_as_json;
pub(crate) mod moved_formulas;
mod moved_rules;
mod names;
mod on_demand_move;
mod patches;
mod tables;
pub(crate) mod without_cells;

pub use self::all_names::AllNames;

pub use tables::RowsToRemove;
pub use tables::TypedHeaders;

use std::borrow::Cow;
use std::collections::BTreeSet;

use moved_formulas::with_older_formulas_changed;
use on_demand_move::follow_family;

use sheetwrite_base::Shift;

use crate::formula::{Formula, FormulaReferences};
use crate::ids::ObjectScope;
use crate::ids::SheetId;
use crate::images::{Image, ImageId, ImageRefusal, Images};
use crate::moved_cells::{
    AfterMove, LineEdit, MadeBy, MoveRefusal, MovedCells, WithoutMissingSheets,
};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object::refusal::ObjectRefusal;
use crate::object::shared::SharedObject;
use crate::object::shifted::Shifted;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::{references_of, Objects};
use crate::problem::Problem;
use crate::record::ChangedFields;
use crate::rules;
use crate::sheet_settings::{SettingsChange, SheetSettings};
use crate::tabs::{SheetKind, TabChange, TabRefusal, Tabs};
use crate::workbook_settings::{WorkbookChange, WorkbookSettings};
#[cfg(test)]
use crate::{
    sheet_name::SheetName,
    tabs::{SheetVisibility, Tab},
};

/// The new text of a formula, which an object of this scope has.
type FormulaRewrite<'c> = dyn Fn(&ObjectScope, &str) -> String + 'c;

/// What a workbook contains besides the content of its cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    tabs: Tabs,

    workbook: WorkbookSettings,
    /// In the order of the ids, without the sheets that have the default ones.
    settings: Vec<(SheetId, SheetSettings)>,
    objects: Objects,
    images: Images,
}

/// Changes that belong together: the tabs change first, then the settings of
/// sheets, then the objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentChanges {
    pub workbook: Vec<WorkbookChange>,
    pub tabs: Vec<TabChange>,
    pub settings: Vec<(SheetId, SettingsChange)>,
    pub objects: ObjectChanges,
    /// Of objects that are there, or that `objects` puts there.
    pub patches: Vec<ObjectPatch>,
}

impl DocumentChanges {
    /// Of an undo: each object that it gives back, whole or in some fields, as it was.
    #[must_use]
    pub fn objects_before(&self) -> Cow<'_, ObjectChanges> {
        if self.patches.is_empty() {
            return Cow::Borrowed(&self.objects);
        }

        let mut all = self.objects.clone();
        for patch in &self.patches {
            all.insert(patch.key(), Some(patch.shared().clone()));
        }
        Cow::Owned(all)
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        let Self {
            workbook,
            tabs,
            settings,
            objects,
            patches,
        } = self;
        workbook.is_empty()
            && tabs.is_empty()
            && settings.is_empty()
            && objects.is_empty()
            && patches.is_empty()
    }

    /// Whether a name or a table changes. Formulas that read it can then give something else,
    /// although nobody has written to a cell.
    pub(crate) fn changes_what_formulas_read(&self) -> bool {
        let whole = self.objects.iter().map(|(key, _)| key.object_type);
        let in_fields = self.patches.iter().map(|patch| patch.key().object_type);
        whole.chain(in_fields).any(ObjectType::is_read_by_formulas)
    }

    /// Whatever it makes of this object, or only of the `fields` that somebody else has changed.
    /// An object that this would remove stays then, with what they changed. Returns whether
    /// there was something to leave out.
    pub(crate) fn leave_out(&mut self, key: &ObjectKey, fields: Option<&ChangedFields>) -> bool {
        let own = self.objects.get(key);
        let mut is_in_it = own.is_some_and(|after| fields.is_none() || after.is_none());
        if is_in_it {
            self.objects.remove(key);
        }

        let patches = std::mem::take(&mut self.patches).into_iter();
        let left = patches.filter_map(|patch| {
            if patch.key() != *key {
                return Some(patch);
            }
            let rest = fields.and_then(|some| patch.clone().without_fields(some));
            is_in_it |= rest.as_ref() != Some(&patch);
            rest
        });
        self.patches = left.collect();
        is_in_it
    }

    /// Of an undo: takes back first what was changed after it. An object that it gives
    /// back whole is right already.
    pub fn add_later_patches(&mut self, mut later: Vec<ObjectPatch>) {
        later.retain(|patch| self.objects.get(&patch.key()).is_none());
        later.append(&mut self.patches);
        self.patches = later;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentRefusal {
    Tab(TabRefusal),
    NoSuchSheet(SheetId),
    /// A dashboard has no cells, rows or columns.
    SheetWithoutCells(SheetId),
    Object(ObjectRefusal),
}

/// What moving cells did to the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovedDocument {
    /// The changed objects as they were before, without the shifted ones.
    pub previous_objects: ObjectChanges,
    pub shifted_objects: Option<ShiftedObjects>,
    /// What an undo has to change after it has moved the cells back.
    pub not_restored_by_moving_back: DocumentChanges,
}

/// The objects that inserted or removed lines moved in place. The edit back
/// restores each of them, so there is no record of them one by one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShiftedObjects {
    edit: LineEdit,
    pub lists: Vec<(ObjectScope, ObjectType)>,
}

/// What moving or loading cells did to the objects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovedObjects {
    /// The changed objects as they were before, without the shifted ones.
    pub previous: ObjectChanges,
    pub shifted: Option<ShiftedObjects>,
    /// What an undo has to change after it has moved the cells back.
    pub not_restored_by_moving_back: ObjectChanges,
    /// The same objects as moving the cells back leaves them.
    pub after_moving_back: ObjectChanges,
    /// What a load corrected in the saved objects.
    pub problems: Vec<Problem>,
}

impl MovedObjects {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        let has_shifted = self
            .shifted
            .as_ref()
            .is_some_and(|all| !all.lists.is_empty());
        self.previous.is_empty() && self.not_restored_by_moving_back.is_empty() && !has_shifted
    }

    /// What an undo has to change after it has moved the cells back. Of an object that is there
    /// then, only the fields that are still wrong: others can have changed the rest since.
    #[must_use]
    pub fn into_way_back(self) -> DocumentChanges {
        let mut objects = self.not_restored_by_moving_back;
        let mut patches = Vec::new();
        for (key, returned) in self.after_moving_back.iter() {
            let original = objects.get(key).cloned().flatten();
            let Some((left, before)) = returned.zip(original) else {
                continue;
            };
            if let Some(patch) = ObjectPatch::between(key.scope.clone(), left, before) {
                objects.remove(key);
                patches.push(patch);
            }
        }

        DocumentChanges {
            objects,
            patches,
            ..DocumentChanges::default()
        }
    }
}

/// The tabs change before the objects, as in [`DocumentChanges`].
pub type TabAndObjectChanges = (Vec<TabChange>, ObjectChanges);

impl DocumentChanges {
    /// As [`ObjectChanges::after_shift`], with the settings.
    #[must_use]
    pub fn after_shift(self, sheet_id: &SheetId, shift: Shift) -> Self {
        let settings = self.settings.into_iter().filter_map(|(own_id, change)| {
            let left = match shift {
                Shift::Lines(lines) if own_id == *sheet_id => change.after_lines(lines).0,
                Shift::Lines(_) | Shift::Cut(_) | Shift::Part(_) => Some(change),
            };
            left.map(|after| (own_id, after))
        });

        Self {
            workbook: self.workbook,
            tabs: self.tabs,
            settings: settings.collect(),
            objects: self.objects.after_shift(sheet_id, shift),
            patches: self.patches,
        }
    }
}

impl From<ObjectChanges> for DocumentChanges {
    fn from(objects: ObjectChanges) -> Self {
        Self {
            objects,
            ..Self::default()
        }
    }
}

impl From<ObjectRefusal> for DocumentRefusal {
    fn from(refusal: ObjectRefusal) -> Self {
        Self::Object(refusal)
    }
}

impl Document {
    #[cfg(test)]
    pub(crate) fn with_sheets(sheet_ids: &[&str]) -> Self {
        Self::with_sheets_of_kind(SheetKind::Worksheet, sheet_ids)
    }

    #[cfg(test)]
    pub(crate) fn with_sheets_of_kind(kind: SheetKind, sheet_ids: &[&str]) -> Self {
        let add = |(place, sheet_id): (usize, &&str)| TabChange::Add {
            place,
            tab: Tab {
                sheet_id: SheetId::new(sheet_id).unwrap(),
                name: SheetName::new(sheet_id).unwrap(),
                visibility: SheetVisibility::Visible,
                kind,
                color: None,
            },
        };

        let mut document = Self::default();
        document
            .change_as_this_person(DocumentChanges {
                tabs: sheet_ids.iter().enumerate().map(add).collect(),
                ..DocumentChanges::default()
            })
            .unwrap();
        document
    }

    #[cfg(test)]
    pub(crate) fn change_as_this_person(
        &mut self,
        changes: DocumentChanges,
    ) -> Result<DocumentChanges, DocumentRefusal> {
        self.change_made_by(changes, MadeBy::ThisPerson)
    }

    #[must_use]
    pub const fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    #[must_use]
    pub const fn workbook_settings(&self) -> &WorkbookSettings {
        &self.workbook
    }

    /// Not a change: another instance of the document had them.
    pub fn set_workbook_settings(&mut self, settings: WorkbookSettings) {
        self.workbook = settings;
    }

    /// `None` for a sheet with the default settings.
    pub fn settings_by_sheet(&self) -> impl Iterator<Item = (&SheetId, &SheetSettings)> {
        self.settings.iter().map(|(sheet_id, own)| (sheet_id, own))
    }

    /// One without anything on its sheets.
    #[must_use]
    pub fn with_tabs(tabs: Tabs) -> Self {
        Self {
            tabs,
            ..Self::default()
        }
    }

    /// Not a change: another instance of the document had them.
    pub fn set_settings(&mut self, sheet_id: &SheetId, settings: SheetSettings) {
        self.with_settings_of(sheet_id, |own| *own = settings);
    }

    /// Whether the change would leave the settings of the sheet as they are.
    #[must_use]
    pub fn has_settings(&self, sheet_id: &SheetId, change: &SettingsChange) -> bool {
        self.settings(sheet_id).map_or_else(
            || SheetSettings::default().has(change),
            |settings| settings.has(change),
        )
    }

    #[must_use]
    pub fn settings(&self, sheet_id: &SheetId) -> Option<&SheetSettings> {
        let place = self.place_of_settings(sheet_id).ok()?;
        self.settings.get(place).map(|(_, settings)| settings)
    }

    /// Whether a protected range or a protected sheet can keep anybody from a cell.
    #[must_use]
    pub fn closes_cells(&self) -> bool {
        let mut settings = self.settings.iter();
        self.objects.has(ObjectType::ProtectedRange)
            || settings.any(|(_, on_sheet)| on_sheet.protection.is_some())
    }

    #[must_use]
    pub const fn objects(&self) -> &Objects {
        &self.objects
    }

    #[must_use]
    pub const fn images(&self) -> &Images {
        &self.images
    }

    /// Why the sheet can't have cells, rows or columns. A sheet that doesn't exist isn't
    /// refused here.
    pub fn check_has_cells(&self, sheet_id: &SheetId) -> Result<(), DocumentRefusal> {
        match self.tabs.tab(sheet_id).map(|tab| tab.kind) {
            Some(SheetKind::Dashboard) => Err(DocumentRefusal::SheetWithoutCells(sheet_id.clone())),
            Some(SheetKind::Worksheet) | None => Ok(()),
        }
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
    ///
    /// Changes that belong together should come in one set: each call compares
    /// them with every merge and note of their sheet.
    pub fn change_made_by(
        &mut self,
        changes: DocumentChanges,
        made_by: MadeBy,
    ) -> Result<DocumentChanges, DocumentRefusal> {
        let patched = self.with_patched_objects(changes.objects, changes.patches)?;
        let (tabs, mut objects) =
            self.change_tabs_and_objects(changes.tabs, patched.changes, made_by)?;

        let mut settings_undo = Vec::new();
        for sheet_id in self.removed_by(&tabs) {
            if let Ok(place) = self.place_of_settings(&sheet_id) {
                let (_, settings) = self.settings.remove(place);
                let restoring = settings.into_changes();
                settings_undo.extend(restoring.map(|change| (sheet_id.clone(), change)));
            }
        }

        let outcome = self.change_settings(changes.settings, &mut settings_undo);
        settings_undo.reverse();
        if let Err(refusal) = outcome {
            self.objects.apply(objects);
            self.restore_tabs(tabs);
            self.restore_settings(settings_undo);
            return Err(refusal);
        }

        // The undo removes an added sheet, and its settings with it.
        settings_undo.retain(|(sheet_id, _)| !removes(&tabs, sheet_id));
        let patches = self.patches_back(&mut objects, patched.keys);
        let of_workbook = changes.workbook.into_iter();
        let mut workbook_undo: Vec<_> = of_workbook
            .filter_map(|change| self.workbook.change(change))
            .collect();
        workbook_undo.reverse();
        Ok(DocumentChanges {
            workbook: workbook_undo,
            tabs,
            settings: settings_undo,
            objects,
            patches,
        })
    }

    /// The part of [`Self::change`] without settings.
    pub(crate) fn change_tabs_and_objects(
        &mut self,
        tabs: Vec<TabChange>,
        objects: ObjectChanges,
        made_by: MadeBy,
    ) -> Result<TabAndObjectChanges, DocumentRefusal> {
        let tabs_undo = self.tabs.change(tabs).map_err(DocumentRefusal::Tab)?;
        self.formulas_may_name_others(&tabs_undo);
        let has_removed_sheets = !self.removed_by(&tabs_undo).is_empty();

        match self.change_objects(objects, has_removed_sheets, made_by) {
            Ok(objects_undo) => Ok((tabs_undo, objects_undo)),
            Err(refusal) => {
                self.restore_tabs(tabs_undo);
                Err(refusal)
            }
        }
    }

    fn restore_tabs(&mut self, undo: Vec<TabChange>) {
        self.formulas_may_name_others(&undo);
        let taken_back = self.tabs.change(undo);
        debug_assert!(taken_back.is_ok(), "the undo of a change that was made");
    }

    /// Formulas name sheets by their names.
    fn formulas_may_name_others(&mut self, changes: &[TabChange]) {
        let keeps_names = |change: &TabChange| {
            matches!(
                change,
                TabChange::Move { .. } | TabChange::Show { .. } | TabChange::Paint { .. }
            )
        };
        if !changes.iter().all(keeps_names) {
            self.objects.forget_formulas();
        }
    }

    fn removed_by(&self, undo: &[TabChange]) -> Vec<SheetId> {
        undo.iter()
            .filter_map(|change| match change {
                TabChange::Add { tab, .. } => Some(&tab.sheet_id),
                TabChange::Remove { .. }
                | TabChange::Rename { .. }
                | TabChange::Move { .. }
                | TabChange::Show { .. }
                | TabChange::Paint { .. } => None,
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

            if change.is_about_cells() {
                self.check_has_cells(&sheet_id)?;
            }

            let inverse = self.change_settings_of(&sheet_id, change);
            undo.extend(inverse.map(|one| (sheet_id, one)));
        }

        Ok(())
    }

    fn restore_settings(&mut self, undo: Vec<(SheetId, SettingsChange)>) {
        for (sheet_id, change) in undo {
            self.change_settings_of(&sheet_id, change);
        }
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
        made_by: MadeBy,
    ) -> Result<ObjectChanges, DocumentRefusal> {
        let mut all_changes = self.on_existing_sheets(changes)?;
        if has_removed_sheets {
            all_changes = all_changes.joined_with(self.effects_of_removal());
        }

        let mut previous =
            self.change_after_move(all_changes, ObjectChanges::default(), made_by)?;
        // One that wasn't there is new, so there is nothing to look up.
        previous.retain(|key, object| object.is_none() || self.objects.shared(key) != object);
        Ok(previous)
    }

    /// Takes away what gives way to other objects after somebody else's edit or an undo. It
    /// is part of what has changed, but not of the edit. Returns `previous` with it.
    fn without_those_giving_way(
        &mut self,
        previous: ObjectChanges,
        made_by: MadeBy,
    ) -> ObjectChanges {
        let leaving = match made_by {
            MadeBy::ThisPerson => BTreeSet::new(),
            MadeBy::Undo | MadeBy::TakingBack => rules::merges_on_tables(&self.objects, &previous),
            MadeBy::Peer => rules::giving_way(&self.objects, &previous),
        };
        if leaving.is_empty() {
            return previous;
        }

        let removed = ObjectChanges::default().removing(leaving.iter().cloned().collect());
        let gone = self.objects.apply(removed);
        let mut changed = previous.joined_with(gone);
        // Where one came with this edit and goes, nothing has changed.
        changed.retain(|key, before| before.is_some() || !leaving.contains(key));

        changed
    }

    /// Puts changed objects in, for everybody who makes a change, an undo or a move. Returns
    /// them as they were before.
    fn take_in(&mut self, mut changes: ObjectChanges, made_by: MadeBy) -> ObjectChanges {
        for (key, change) in changes.as_mut_slice() {
            self.keep_numbers(key, change, made_by);
        }
        self.objects.apply(changes)
    }

    /// A table goes on counting its columns where it was. After an edit that is taken back it
    /// must not: the others would give its next column another number.
    fn keep_numbers(&self, key: &ObjectKey, change: &mut Option<SharedObject>, made_by: MadeBy) {
        if made_by == MadeBy::TakingBack {
            return;
        }
        let Some(DocumentObject::Table(after)) = change.as_deref() else {
            return;
        };
        let before = match self.objects.object(key) {
            Some(DocumentObject::Table(before)) => Some(&**before),
            _ => None,
        };
        if let Some(table) = after.with_numbers_of(before) {
            *change = Some(DocumentObject::Table(Box::new(table)).into());
        }
    }

    /// Returns `moved` with the changed objects, all as they were before the
    /// move. If the changes break a rule, the move is taken back as well.
    fn change_after_move(
        &mut self,
        changes: ObjectChanges,
        moved: ObjectChanges,
        made_by: MadeBy,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let applied = self.take_in(changes, made_by);
        let replaced = self.without_those_giving_way(applied, made_by);
        let mut outcome = rules::check(&self.objects, &self.images, &replaced);
        if made_by == MadeBy::ThisPerson {
            outcome = outcome.and_then(|()| rules::check_that_rows_stay(&self.objects, &replaced));
        }
        let previous = moved.joined_with(replaced);
        if let Err(refusal) = outcome {
            self.objects.apply(previous);
            return Err(refusal);
        }

        Ok(previous)
    }

    /// The changes, with new objects that point only to sheets that exist. One
    /// that has its own place on a missing sheet is refused.
    fn on_existing_sheets(&self, changes: ObjectChanges) -> Result<ObjectChanges, DocumentRefusal> {
        let missing = changes
            .iter()
            .find(|(key, object)| object.is_none() && self.objects.shared(key).is_none());
        if let Some((key, _)) = missing {
            return Err(ObjectRefusal::NotFound(key.clone()).into());
        }

        let mut existing = changes;
        for (key, change) in existing.as_mut_slice() {
            let Some(object) = change else {
                continue;
            };

            self.check_sheet(key)?;
            match object.without_missing_sheets(&self.tabs) {
                WithoutMissingSheets::Same => {}
                WithoutMissingSheets::Changed(changed) => *change = Some(changed.into()),
                WithoutMissingSheets::OnMissingSheet { sheet_id, .. } => {
                    return Err(DocumentRefusal::NoSuchSheet(sheet_id));
                }
            }
        }

        Ok(existing)
    }

    /// Whether the object can be on its sheet.
    fn check_sheet(&self, key: &ObjectKey) -> Result<(), DocumentRefusal> {
        let ObjectScope::Sheet(sheet_id) = &key.scope else {
            return Ok(());
        };
        let Some(tab) = self.tabs.tab(sheet_id) else {
            return Err(DocumentRefusal::NoSuchSheet(sheet_id.clone()));
        };
        if !rules::can_have(tab.kind, key.object_type) {
            return Err(ObjectRefusal::WrongKindOfSheet(key.clone()).into());
        }

        Ok(())
    }

    /// Objects on a removed sheet go with it, and others lose what they had
    /// there.
    fn effects_of_removal(&self) -> ObjectChanges {
        let mut effects = ObjectChanges::default();
        for (scope, object) in self.objects.all() {
            let key = ObjectKey::of(object, scope);
            if self.check_sheet(&key).is_err() {
                effects.push(key, None);
                continue;
            }

            let left = match object.without_missing_sheets(&self.tabs) {
                WithoutMissingSheets::Same => continue,
                WithoutMissingSheets::Changed(changed) => Some(changed),
                WithoutMissingSheets::OnMissingSheet { left, .. } => left,
            };
            effects.push(key, left.map(SharedObject::from));
        }

        effects
    }

    /// Those of these objects that would lose something without the sheet: a formula names it,
    /// or the object reads cells there.
    #[must_use]
    pub fn objects_that_read(
        &self,
        sheet_id: &SheetId,
        keys: &[ObjectKey],
        formulas: &dyn FormulaReferences,
    ) -> Vec<ObjectKey> {
        let mut without = self.tabs.clone();
        let removal = TabChange::Remove {
            sheet_id: sheet_id.clone(),
        };
        if keys.is_empty() || without.change(vec![removal]).is_err() {
            return Vec::new();
        }

        let reads = |object: &DocumentObject| {
            let references = references_of(object, formulas);
            let mut named = references.iter().flat_map(|all| all.iter().flatten());
            let is_same = matches!(
                object.without_missing_sheets(&without),
                WithoutMissingSheets::Same
            );
            !is_same || named.any(|own| own.sheet_id.as_ref() == Some(sheet_id))
        };
        let readers = keys
            .iter()
            .filter(|key| self.objects.object(key).is_some_and(reads));
        readers.cloned().collect()
    }

    /// Makes objects and settings follow their cells and then makes the changes,
    /// or does nothing if either can't be done. Objects that keep the rules also
    /// keep them when their cells move. Only a limit on their number can be
    /// passed, by a cut to another sheet.
    ///
    /// The undo of a move is a move back with the objects of
    /// [`MovedDocument::not_restored_by_moving_back`], and then its settings,
    /// which can't be refused.
    pub fn move_cells(
        &mut self,
        moved: &MovedCells<'_>,
        changes: ObjectChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedDocument, DocumentRefusal> {
        let objects = self.move_objects(moved, changes, formulas)?;
        Ok(MovedDocument {
            previous_objects: objects.previous,
            shifted_objects: objects.shifted,
            not_restored_by_moving_back: DocumentChanges {
                settings: self.move_settings(moved),
                objects: objects.not_restored_by_moving_back,
                ..DocumentChanges::default()
            },
        })
    }

    /// Takes [`Self::move_cells`] back, when the cells couldn't move after all.
    pub fn take_back(&mut self, moved: &MovedCells<'_>, outcome: MovedDocument) {
        self.take_back_objects(MovedObjects {
            previous: outcome.previous_objects,
            shifted: outcome.shifted_objects,
            not_restored_by_moving_back: outcome.not_restored_by_moving_back.objects,
            after_moving_back: ObjectChanges::default(),
            problems: Vec::new(),
        });
        self.move_settings(&moved.reversed());
        self.restore_settings(outcome.not_restored_by_moving_back.settings);
    }

    /// [`Self::move_cells`] without the settings, as
    /// [`Self::change_tabs_and_objects`].
    pub fn move_objects(
        &mut self,
        moved: &MovedCells<'_>,
        changes: ObjectChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedObjects, DocumentRefusal> {
        let Some(edit) = moved.line_edit().filter(|_| changes.is_empty()) else {
            return self.move_and_record(moved, changes, formulas);
        };

        let outcome = self.move_with_lines(moved, edit, formulas);
        match (outcome, moved.maker()) {
            // The merge has to go, and only a move that records everything knows where
            // it was before.
            (
                Err(ObjectRefusal::OverlapsMerge(_) | ObjectRefusal::OverlapsTable(_)),
                MadeBy::Undo | MadeBy::TakingBack | MadeBy::Peer,
            ) => self.move_and_record(moved, changes, formulas),
            (moved_or_refused, _) => Ok(moved_or_refused?),
        }
    }

    /// [`Self::move_objects`] for a sheet with any number of objects: only those
    /// that the edit back doesn't restore cost memory.
    fn move_with_lines(
        &mut self,
        moved: &MovedCells<'_>,
        edit: LineEdit,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedObjects, ObjectRefusal> {
        let back = moved.reversed();
        let mut changes = ObjectChanges::default();
        let mut outcome = MovedObjects::default();
        let mut some_follow_on_demand = false;

        self.objects.read_formulas(formulas);
        for (scope, object) in self.objects.concerned_by(&moved.sheet_ids()) {
            if object.follows_on_demand() {
                some_follow_on_demand = true;
                continue;
            }

            if object.shifted(scope, &edit) != Shifted::NeedsRecord {
                continue;
            }

            let key = ObjectKey::of(object, scope);
            let mut after = object_after(object, scope, moved)?;
            self.keep_numbers(&key, &mut after, moved.maker());
            let returned = match &after {
                Some(there) => object_after(there, scope, &back)?,
                None => None,
            };

            if returned.as_ref() != Some(object) {
                let restored = Some(object.clone());
                outcome
                    .not_restored_by_moving_back
                    .push(key.clone(), restored);
                outcome.after_moving_back.push(key.clone(), returned);
            }

            if after.as_ref() != Some(object) {
                changes.push(key, after);
            }
        }

        let mut on_demand = ObjectChanges::default();
        if some_follow_on_demand {
            on_demand = follow_family(self, moved, formulas, on_demand)?;
        }

        let lists = self.objects.shift(&edit);
        outcome.shifted = Some(ShiftedObjects { edit, lists });
        outcome.previous = self.take_in(changes, moved.maker());
        if !some_follow_on_demand {
            return Ok(outcome);
        }

        let previous = self.take_in(on_demand, moved.maker());
        self.objects.read_formulas(formulas);
        let left = rules::check_tables(&self.objects, &previous)
            .and_then(|()| follow_family(self, &back, formulas, ObjectChanges::default()))
            .map(|followed_back| self.left_by_moving_back(&previous, &followed_back));
        outcome.previous = outcome.previous.joined_with(previous);

        match left {
            Ok([not_restored, returned]) => {
                let restored = outcome.not_restored_by_moving_back;
                outcome.not_restored_by_moving_back = restored.joined_with(not_restored);
                outcome.after_moving_back = outcome.after_moving_back.joined_with(returned);
                Ok(outcome)
            }
            // An edit that can't be undone isn't made.
            Err(refusal) => {
                self.take_back_objects(outcome);
                Err(refusal)
            }
        }
    }

    fn move_and_record(
        &mut self,
        moved: &MovedCells<'_>,
        changes: ObjectChanges,
        formulas: &dyn FormulaReferences,
    ) -> Result<MovedObjects, DocumentRefusal> {
        let made_by = moved.maker();
        self.objects.read_formulas(formulas);
        let moved_objects = self.take_in(self.changes_of_move(moved, formulas)?, made_by);
        let existing = match self.on_existing_sheets(changes) {
            Ok(existing) => existing,
            Err(refusal) => {
                self.objects.apply(moved_objects);
                return Err(refusal);
            }
        };

        let changed = self.change_after_move(existing, moved_objects, made_by)?;
        let previous = self.without_those_giving_way(changed, made_by);
        self.objects.read_formulas(formulas);
        let checked = rules::check_tables(&self.objects, &previous);
        let back = match checked.and_then(|()| self.changes_of_move(&moved.reversed(), formulas)) {
            Ok(back) => back,
            // An edit that can't be undone isn't made.
            Err(refusal) => {
                self.objects.apply(previous);
                return Err(refusal.into());
            }
        };

        let [not_restored_by_moving_back, after_moving_back] =
            self.left_by_moving_back(&previous, &back);

        Ok(MovedObjects {
            previous,
            shifted: None,
            not_restored_by_moving_back,
            after_moving_back,
            problems: Vec::new(),
        })
    }

    /// What moving the cells back doesn't restore: the objects as they were, and as
    /// moving back leaves them. It can also change an object that the move left as
    /// it was.
    fn left_by_moving_back(
        &self,
        previous: &ObjectChanges,
        back: &ObjectChanges,
    ) -> [ObjectChanges; 2] {
        let mut not_restored = ObjectChanges::default();
        let mut after_moving_back = ObjectChanges::default();
        previous.side_by_side(back, |key, both| {
            let [original, returned] = both.map(|change| match change {
                Some(object) => object.as_ref(),
                None => self.objects.shared(key),
            });

            if returned != original {
                not_restored.push(key.clone(), original.cloned());
                after_moving_back.push(key.clone(), returned.cloned());
            }
        });

        [not_restored, after_moving_back]
    }

    /// Takes [`Self::move_objects`] back.
    pub fn take_back_objects(&mut self, moved: MovedObjects) {
        if let Some(ShiftedObjects { edit, .. }) = moved.shifted {
            self.objects.shift(&edit.reversed());
            // The edit back can also move an object that the edit left in place.
            self.objects.apply(moved.not_restored_by_moving_back);
        }

        self.objects.apply(moved.previous);
    }

    /// The settings follow their rows and columns. Returns what an undo has to change
    /// after it has moved the cells back.
    pub fn move_settings(&mut self, moved: &MovedCells<'_>) -> Vec<(SheetId, SettingsChange)> {
        let on_sheet = |sheet_id: &SheetId, undo: Vec<SettingsChange>| {
            let changes = undo.into_iter();
            changes
                .map(|change| (sheet_id.clone(), change))
                .collect::<Vec<_>>()
        };

        if let Some((sheet_id, shift)) = moved.shift_on_sheet() {
            let undo = self.with_settings_of(sheet_id, |settings| settings.shift(shift));
            on_sheet(sheet_id, undo)
        } else if let Some(between) = moved.cut_between_sheets() {
            let (source_id, target_id, cut) = (between.source_id, between.target_id, between.cut);
            let (taken, undo_at_source) =
                self.with_settings_of(source_id, |settings| settings.cut(cut));
            let undo = self.with_settings_of(target_id, |settings| settings.paste(cut, taken));

            let mut all = on_sheet(target_id, undo);
            all.extend(on_sheet(source_id, undo_at_source));
            all
        } else {
            // A sort leaves the settings where they are.
            Vec::new()
        }
    }

    fn changes_of_move(
        &self,
        moved: &MovedCells<'_>,
        formulas: &dyn FormulaReferences,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        let mut arrivals = Vec::new();
        let mut some_follow_on_demand = false;

        for (scope, object) in self.objects.concerned_by(&moved.sheet_ids()) {
            if object.follows_on_demand() {
                some_follow_on_demand = true;
                continue;
            }

            match object.after_move(scope, moved) {
                AfterMove::Same => {}
                AfterMove::Changed {
                    on_own_sheet,
                    on_target_sheet,
                } => {
                    let key = ObjectKey::of(object, scope);
                    changes.push(key, on_own_sheet.map(SharedObject::from));
                    arrivals.extend(on_target_sheet);
                }
                AfterMove::Refused(refusal) => {
                    return Err(refusal_of(refusal, ObjectKey::of(object, scope)));
                }
            }
        }

        // A list of their own: they mostly come in the order of their ids.
        let mut arrived = ObjectChanges::default();
        if let Some(target_sheet_id) = moved.target_sheet_id() {
            for object in arrivals {
                self.add_arrival(&mut arrived, &changes, target_sheet_id, object);
            }
        }

        let resident = arrived.joined_with(changes);
        if some_follow_on_demand {
            follow_family(self, moved, formulas, resident)
        } else {
            Ok(resident)
        }
    }

    /// Changes the text of every formula, as the new name of a sheet, a table or a
    /// column does. Returns the changes that undo it.
    pub fn change_formulas(
        &mut self,
        change: &FormulaRewrite<'_>,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        self.change_older_formulas(&ObjectChanges::default(), change)
    }

    /// `before` has the objects as they were before the change that gave the new name. A text
    /// that came with that change is right already: when two columns trade their names, it
    /// would get the wrong one.
    fn change_older_formulas(
        &mut self,
        before: &ObjectChanges,
        change: &FormulaRewrite<'_>,
    ) -> Result<ObjectChanges, ObjectRefusal> {
        let mut changes = ObjectChanges::default();
        for (scope, object) in self.objects.all() {
            if object.with_spellings(&mut Formula::clone).is_none() {
                continue;
            }

            let key = ObjectKey::of(object, scope);
            let was = match before.get(&key) {
                Some(None) => continue,
                Some(Some(was)) => Some(&**was),
                None => None,
            };
            let after = with_older_formulas_changed(object, was, &|formula| change(scope, formula))
                .ok_or_else(|| ObjectRefusal::FormulaTooLong(key.clone()))?;
            if after != **object {
                changes.push(key, Some(after.into()));
            }
        }

        Ok(self.objects.apply(changes))
    }

    /// As [`Self::change_formulas`], after the change that `undo` takes back. Texts that came
    /// with it stay. What undoes this leaves the other fields alone.
    pub fn change_formulas_by_field(
        &mut self,
        undo: &DocumentChanges,
        change: &FormulaRewrite<'_>,
    ) -> Result<Vec<ObjectPatch>, ObjectRefusal> {
        let mut older = self.change_older_formulas(&undo.objects_before(), change)?;
        let keys = older.iter().map(|(key, _)| key.clone()).collect();

        Ok(self.patches_back(&mut older, keys))
    }

    fn object_after<'d>(
        &'d self,
        changes: &'d ObjectChanges,
        key: &ObjectKey,
    ) -> Option<&'d SharedObject> {
        match changes.get(key) {
            Some(changed) => changed.as_ref(),
            None => self.objects.shared(key),
        }
    }

    /// An object keeps its id on the sheet it was cut to, unless another one
    /// has it there. Two parts of one object become one again.
    fn add_arrival(
        &self,
        arrived: &mut ObjectChanges,
        changes: &ObjectChanges,
        sheet_id: &SheetId,
        arrival: DocumentObject,
    ) {
        let mut object = arrival;
        let mut key = ObjectKey::of(&object, &ObjectScope::Sheet(sheet_id.clone()));
        let own_id = key.id.clone();

        for number in 2.. {
            let there = match arrived.get(&key) {
                Some(changed) => changed.as_ref(),
                None => self.object_after(changes, &key),
            };

            let Some(other) = there else { break };
            if let Some(whole) = object.joined_with(other) {
                object = whole;
                break;
            }

            key.id = own_id.with_number(number);
            object.set_id(key.id.clone());
        }

        arrived.insert(key, Some(object.into()));
    }
}

/// For an edit of one sheet; `None` when the object goes.
fn object_after(
    object: &SharedObject,
    scope: &ObjectScope,
    moved: &MovedCells<'_>,
) -> Result<Option<SharedObject>, ObjectRefusal> {
    match object.after_move(scope, moved) {
        AfterMove::Same => Ok(Some(object.clone())),
        AfterMove::Changed { on_own_sheet, .. } => Ok(on_own_sheet.map(SharedObject::from)),
        AfterMove::Refused(refusal) => Err(refusal_of(refusal, ObjectKey::of(object, scope))),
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
