mod by_area;
mod by_name;
mod by_named_sheet;
mod revisions;
mod saved_names;
mod sorted_blocks;

use std::cell::OnceCell;
use std::collections::BTreeSet;

use sheetwrite_base::{Area, NameKey};

use crate::formula::FormulaReferences;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::moved_cells::LineEdit;
use crate::object::change::{ChangedObject, ObjectChanges, ObjectKey};
use crate::object::shared::SharedObject;
use crate::object::shifted::Shifted;
use crate::object::DocumentObject;
use crate::object_type::{MovedBy, ObjectType};
use crate::sheet_area::SheetArea;
use by_area::IdsByArea;
use by_name::IdsByName;
use by_named_sheet::ObjectsByNamedSheet;

pub(crate) use by_area::for_each_area;
pub(crate) use by_name::own_name;
pub(crate) use by_named_sheet::references_of;
pub(crate) use by_named_sheet::ObjectReferences;
pub(crate) use revisions::Revisions;
pub use saved_names::SavedNames;

/// The objects of a workbook in the order of their keys, so that every peer has
/// them in the same order.
#[derive(Clone, Debug, Default)]
pub struct Objects {
    /// In the order of scope and type, none of them empty.
    lists: Vec<ObjectList>,
    by_named_sheet: ObjectsByNamedSheet,
    revisions: Revisions<(ObjectScope, ObjectType)>,
    /// Empty once one of them has changed.
    saved_names: OnceCell<SavedNames>,
}

impl PartialEq for Objects {
    /// `by_named_sheet` says nothing that the objects don't, and two ways to the same
    /// objects can have other revisions.
    fn eq(&self, other: &Self) -> bool {
        self.lists == other.lists
    }
}

impl Eq for Objects {}

/// The objects of one type on one sheet, or in the workbook.
#[derive(Clone, Debug)]
struct ObjectList {
    scope: ObjectScope,
    object_type: ObjectType,
    /// In the order of their ids.
    objects: Vec<SharedObject>,
    by_area: IdsByArea,
    by_name: IdsByName,
}

/// None for an object of the workbook.
#[must_use]
pub fn cells_of_object(key: &ObjectKey, object: &DocumentObject) -> Vec<SheetArea> {
    let mut cells = Vec::new();
    if let ObjectScope::Sheet(sheet_id) = &key.scope {
        for_each_area(object, &mut |area| {
            cells.push(SheetArea {
                sheet_id: sheet_id.clone(),
                area,
            });
        });
    }
    cells
}

impl Objects {
    #[must_use]
    pub fn object(&self, key: &ObjectKey) -> Option<&DocumentObject> {
        self.shared(key).map(|object| &**object)
    }

    /// These objects as they are now. One that isn't there goes.
    #[must_use]
    pub fn as_changes(&self, keys: BTreeSet<ObjectKey>) -> ObjectChanges {
        let mut changes = ObjectChanges::default();
        for key in keys {
            let object = self.shared(&key).cloned();
            changes.push(key, object);
        }
        changes
    }

    pub(crate) fn shared(&self, key: &ObjectKey) -> Option<&SharedObject> {
        let list = self.list(&key.scope, key.object_type)?;
        let place = list.place(&key.id).ok()?;
        list.objects.get(place)
    }

    pub fn iter(
        &self,
        scope: &ObjectScope,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &DocumentObject> {
        self.list(scope, object_type)
            .into_iter()
            .flat_map(|list| &list.objects)
            .map(|object| &**object)
    }

    /// In the order of their keys.
    pub(crate) fn all(&self) -> impl Iterator<Item = (&ObjectScope, &SharedObject)> {
        self.lists
            .iter()
            .flat_map(|list| list.objects.iter().map(|object| (&list.scope, object)))
    }

    /// Reads the formulas of the objects that have changed since the last time.
    pub(crate) fn read_formulas(&mut self, formulas: &dyn FormulaReferences) {
        self.by_named_sheet.update(&self.lists, formulas);
    }

    /// For another sheet that may have the name that a formula uses.
    pub(crate) fn forget_formulas(&mut self) {
        self.by_named_sheet.forget();
    }

    /// After [`Self::read_formulas`].
    pub(crate) fn references(&self, key: &ObjectKey) -> ObjectReferences {
        self.by_named_sheet.references(key)
    }

    /// The objects that an edit of these sheets can change, in the order of their
    /// keys, after [`Self::read_formulas`].
    pub(crate) fn concerned_by(
        &self,
        sheet_ids: &[&SheetId],
    ) -> Vec<(&ObjectScope, &SharedObject)> {
        let mut concerned = Vec::new();
        for list in &self.lists {
            match list.concerned_by(sheet_ids, &self.by_named_sheet) {
                Concerned::All => {
                    concerned.extend(list.objects.iter().map(|object| (&list.scope, object)));
                }
                Concerned::At(places) => {
                    let objects = places.iter().filter_map(|&place| list.objects.get(place));
                    concerned.extend(objects.map(|object| (&list.scope, object)));
                }
            }
        }

        concerned
    }

    /// Another number whenever an object of this type has changed there.
    #[must_use]
    pub fn revision(&self, scope: &ObjectScope, object_type: ObjectType) -> u64 {
        self.revisions.of(&(scope.clone(), object_type))
    }

    pub(crate) fn count(&self, scope: &ObjectScope, object_type: ObjectType) -> usize {
        self.list(scope, object_type)
            .map_or(0, |list| list.objects.len())
    }

    #[must_use]
    pub fn has(&self, object_type: ObjectType) -> bool {
        self.lists
            .iter()
            .any(|list| list.object_type == object_type)
    }

    /// The objects of these types, on every sheet, with this name of their own.
    pub(crate) fn named<'n>(
        &'n self,
        object_types: &'n [ObjectType],
        name: &'n NameKey,
    ) -> impl Iterator<Item = ObjectKey> + 'n {
        let of_types = move |list: &&ObjectList| object_types.contains(&list.object_type);

        self.lists.iter().filter(of_types).flat_map(move |list| {
            list.by_name.ids(name).map(|id| ObjectKey {
                scope: list.scope.clone(),
                object_type: list.object_type,
                id: id.clone(),
            })
        })
    }

    /// The objects that are on a cell of these areas, in the order of their ids.
    #[must_use]
    pub fn meeting(
        &self,
        scope: &ObjectScope,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<&DocumentObject> {
        let Some(list) = self.list(scope, object_type) else {
            return Vec::new();
        };

        let mut places = Vec::new();
        for &cells in areas {
            list.by_area
                .meeting(cells, &mut |id| places.extend(list.place(id)));
        }
        places.sort_unstable();
        places.dedup();

        places
            .into_iter()
            .filter_map(|place| list.objects.get(place).map(|object| &**object))
            .collect()
    }

    /// Whether an object of this type is on some of these cells.
    #[must_use]
    pub fn are_on(&self, scope: &ObjectScope, object_type: ObjectType, cells: Area) -> bool {
        let mut is_found = false;
        if let Some(list) = self.list(scope, object_type) {
            list.by_area.meeting(cells, &mut |_| is_found = true);
        }

        is_found
    }

    /// These objects as they are; `None` for one that isn't here.
    #[must_use]
    pub fn as_they_are<'k>(&self, keys: impl IntoIterator<Item = &'k ObjectKey>) -> ObjectChanges {
        let mut all = ObjectChanges::default();
        for key in keys {
            all.insert(key.clone(), self.shared(key).cloned());
        }
        all
    }

    /// The changes without removals of objects that aren't here any more. `None` when that
    /// leaves all of them.
    #[must_use]
    pub fn without_gone(&self, changes: &ObjectChanges) -> Option<ObjectChanges> {
        let is_gone = |key: &ObjectKey, is_removed: bool| is_removed && self.object(key).is_none();
        let mut all = changes.iter();
        all.any(|(key, now)| is_gone(key, now.is_none())).then(|| {
            let mut left = changes.clone();
            left.retain(|key, now| !is_gone(key, now.is_none()));
            left
        })
    }

    /// Those of one sheet come together.
    pub(crate) fn of_types<'o>(
        &'o self,
        object_types: &'o [ObjectType],
    ) -> impl Iterator<Item = (&'o ObjectScope, &'o DocumentObject)> {
        self.lists
            .iter()
            .filter(|list| object_types.contains(&list.object_type))
            .flat_map(|list| list.objects.iter().map(|object| (&list.scope, &**object)))
    }

    /// The tables and defined names as they are now. Until one changes, all share one list.
    #[must_use]
    pub fn saved_names(&self) -> SavedNames {
        let saved = self.saved_names.get_or_init(|| SavedNames::of(self));
        saved.clone()
    }

    /// Makes the changes without a check, and returns the changed objects as
    /// they were before.
    pub(crate) fn apply(&mut self, mut changes: ObjectChanges) -> ObjectChanges {
        for (key, _) in changes.iter() {
            self.by_named_sheet.has_changed(key);
        }
        let mut rest = changes.as_mut_slice();
        while let Some((first, _)) = rest.first() {
            let (scope, object_type) = (first.scope.clone(), first.object_type);
            let count = rest.partition_point(|(key, _)| key.is_in(&scope, object_type));
            let (of_one_list, others) = rest.split_at_mut(count);
            rest = others;

            self.revisions.raise(&(scope.clone(), object_type));
            if SavedNames::has(object_type) {
                self.saved_names.take();
            }
            let place = match self.place(&scope, object_type) {
                Ok(place) => place,
                Err(place) => {
                    self.lists
                        .insert(place, ObjectList::new(scope, object_type));
                    place
                }
            };

            let list = &mut self.lists[place];
            list.exchange(of_one_list);
            if list.objects.is_empty() {
                self.lists.remove(place);
            }
        }

        changes
    }

    /// Moves the objects in place that the edit back restores exactly, and leaves
    /// the others. Returns which lists changed.
    pub(crate) fn shift(&mut self, edit: &LineEdit) -> Vec<(ObjectScope, ObjectType)> {
        let mut changed = Vec::new();
        for list in &mut self.lists {
            let concerned = list.concerned_by(&[edit.sheet_id()], &self.by_named_sheet);
            if list.shift(edit, &concerned) {
                let shifted = (list.scope.clone(), list.object_type);
                self.revisions.raise(&shifted);
                changed.push(shifted);
            }
        }

        changed
    }

    fn list(&self, scope: &ObjectScope, object_type: ObjectType) -> Option<&ObjectList> {
        self.lists.get(self.place(scope, object_type).ok()?)
    }

    fn place(&self, scope: &ObjectScope, object_type: ObjectType) -> Result<usize, usize> {
        self.lists
            .binary_search_by(|list| (&list.scope, list.object_type).cmp(&(scope, object_type)))
    }
}

/// Which objects of a list an edit can change.
enum Concerned {
    All,
    /// In their order.
    At(Vec<usize>),
}

impl PartialEq for ObjectList {
    /// `by_area` and `by_name` say nothing that the objects don't.
    fn eq(&self, other: &Self) -> bool {
        self.scope == other.scope
            && self.object_type == other.object_type
            && self.objects == other.objects
    }
}

impl Eq for ObjectList {}

impl ObjectList {
    fn new(scope: ObjectScope, object_type: ObjectType) -> Self {
        Self {
            scope,
            object_type,
            objects: Vec::new(),
            by_area: IdsByArea::default(),
            by_name: IdsByName::default(),
        }
    }

    fn concerned_by(&self, sheet_ids: &[&SheetId], by_sheet: &ObjectsByNamedSheet) -> Concerned {
        let is_edited =
            matches!(&self.scope, ObjectScope::Sheet(sheet_id) if sheet_ids.contains(&sheet_id));
        if is_edited {
            return Concerned::All;
        }
        match self.object_type.moved_by() {
            MovedBy::AnySheet => return Concerned::All,
            MovedBy::ItsOwnSheet => return Concerned::At(Vec::new()),
            MovedBy::NamedSheets => {}
        }

        // Taking back a refused edit doesn't read the formulas first.
        if !by_sheet.is_up_to_date() {
            return Concerned::All;
        }

        let mut places: Vec<usize> = Vec::new();
        for sheet_id in sheet_ids {
            for id in by_sheet.naming(sheet_id, self) {
                places.extend(self.place(id));
            }
        }

        // Each sheet gives them in order.
        if sheet_ids.len() > 1 {
            places.sort_unstable();
            places.dedup();
        }
        Concerned::At(places)
    }

    /// [`Objects::shift`] for one list. Returns whether an object moved.
    fn shift(&mut self, edit: &LineEdit, concerned: &Concerned) -> bool {
        let mut is_changed = false;
        let mut shift = |object: &mut SharedObject| {
            if let Shifted::To(place) = object.shifted(&self.scope, edit) {
                object.to_mut().shift_to(place);
                is_changed = true;
            }
        };

        match concerned {
            Concerned::All => self.objects.iter_mut().for_each(shift),
            Concerned::At(places) => {
                for &place in places {
                    self.objects.get_mut(place).into_iter().for_each(&mut shift);
                }
            }
        }

        if is_changed {
            self.by_area = IdsByArea::new(&self.objects);
        }

        is_changed
    }

    fn place(&self, id: &ObjectId) -> Result<usize, usize> {
        self.objects.binary_search_by(|object| object.id().cmp(id))
    }

    /// Puts each new object in the place of the old one, and the old one in the
    /// changes.
    fn exchange(&mut self, changes: &mut [ChangedObject]) {
        if let [(key, object)] = changes {
            self.exchange_one(&key.id, object);
        } else {
            self.exchange_many(changes);
        }
    }

    fn exchange_one(&mut self, id: &ObjectId, change: &mut Option<SharedObject>) {
        let new = change.take();
        if let Some(object) = &new {
            self.by_area.insert(object);
            self.by_name.insert(object);
        }

        *change = match (self.place(id), new) {
            (Ok(place), Some(object)) => Some(std::mem::replace(&mut self.objects[place], object)),
            (Ok(place), None) => Some(self.objects.remove(place)),
            (Err(place), Some(object)) => {
                self.objects.insert(place, object);
                None
            }
            (Err(_), None) => None,
        };

        if let Some(old) = change {
            self.by_area.remove(old);
            self.by_name.remove(old);
        }
    }

    /// One pass over both lists, because each insertion on its own would move
    /// all objects after it.
    fn exchange_many(&mut self, changes: &mut [ChangedObject]) {
        let count = self.objects.len() + changes.len();
        let before = std::mem::replace(&mut self.objects, Vec::with_capacity(count));
        let mut unchanged = before.into_iter().peekable();
        for (key, change) in changes {
            while let Some(object) = unchanged.next_if(|object| *object.id() < key.id) {
                self.objects.push(object);
            }

            let old = unchanged.next_if(|object| *object.id() == key.id);
            self.objects.extend(std::mem::replace(change, old));
        }

        self.objects.extend(unchanged);
        self.by_area = IdsByArea::new(&self.objects);
        self.by_name = IdsByName::new(&self.objects);
    }
}
