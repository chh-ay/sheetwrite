mod by_name;
mod by_row;

use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::LineEdit;
use crate::object::change::{ChangedObject, ObjectChanges, ObjectKey};
use crate::object::shared::SharedObject;
use crate::object::shifted::Shifted;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use by_name::IdsByName;
use by_row::ObjectsByRow;

pub(crate) use by_name::name_in_formulas;
pub(crate) use by_row::exclusive_area;

/// The objects of a workbook in the order of their keys, so that every peer has
/// them in the same order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Objects {
    /// In the order of scope and type, none of them empty.
    lists: Vec<ObjectList>,
}

/// The objects of one type on one sheet, or in the workbook.
#[derive(Clone, Debug)]
struct ObjectList {
    scope: ObjectScope,
    object_type: ObjectType,
    /// In the order of their ids.
    objects: Vec<SharedObject>,
    /// Kept up while objects change one at a time. Many at once drop it.
    by_row: Option<ObjectsByRow>,
    by_name: IdsByName,
}

impl Objects {
    #[must_use]
    pub fn object(&self, key: &ObjectKey) -> Option<&DocumentObject> {
        self.shared(key).map(|object| &**object)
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

    pub(crate) fn has(&self, object_type: ObjectType) -> bool {
        self.lists
            .iter()
            .any(|list| list.object_type == object_type)
    }

    /// The tables and defined names, on every sheet, with this name in formulas.
    pub(crate) fn named<'n>(
        &'n self,
        folded_name: &'n str,
    ) -> impl Iterator<Item = ObjectKey> + 'n {
        self.lists.iter().flat_map(move |list| {
            list.by_name.ids(folded_name).map(|id| ObjectKey {
                scope: list.scope.clone(),
                object_type: list.object_type,
                id: id.clone(),
            })
        })
    }

    /// The objects with an area of their own that reach one of these rows.
    pub(crate) fn on_rows(
        &self,
        scope: &ObjectScope,
        object_type: ObjectType,
        [first, last]: [u32; 2],
    ) -> Vec<&SharedObject> {
        let Some(list) = self.list(scope, object_type) else {
            return Vec::new();
        };

        match &list.by_row {
            Some(by_row) => by_row.on_rows([first, last]),
            None => by_row::on_rows(&list.objects, [first, last]),
        }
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

    /// Makes the changes without a check, and returns the changed objects as
    /// they were before.
    pub(crate) fn apply(&mut self, mut changes: ObjectChanges) -> ObjectChanges {
        let mut rest = changes.as_mut_slice();
        while let Some((first, _)) = rest.first() {
            let (scope, object_type) = (first.scope.clone(), first.object_type);
            let count = rest.partition_point(|(key, _)| key.is_in(&scope, object_type));
            let (of_one_list, others) = rest.split_at_mut(count);
            rest = others;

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
            if list.shift(edit) {
                changed.push((list.scope.clone(), list.object_type));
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

impl PartialEq for ObjectList {
    /// `by_row` and `by_name` say nothing that the objects don't.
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
            by_row: None,
            by_name: IdsByName::default(),
        }
    }

    /// [`Objects::shift`] for one list. Returns whether an object moved.
    fn shift(&mut self, edit: &LineEdit) -> bool {
        let mut is_changed = false;
        for object in &mut self.objects {
            if let Shifted::To(places) = object.shifted(&self.scope, edit) {
                // It holds the objects too, and each would be copied.
                self.by_row = None;
                object.to_mut().shift_to(places);
                is_changed = true;
            }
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
            self.by_name.insert(object);
            if let Some(by_row) = &mut self.by_row {
                by_row.insert(object);
            }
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
            self.by_name.remove(old);
        }

        match (&mut self.by_row, change) {
            (Some(by_row), Some(old)) => by_row.remove(old),
            (Some(_), None) => {}
            (by_row @ None, _) => *by_row = ObjectsByRow::new(&self.objects),
        }
    }

    /// One pass over both lists, because each insertion on its own would move
    /// all objects after it.
    fn exchange_many(&mut self, changes: &mut [ChangedObject]) {
        self.by_row = None;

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
        self.by_name = IdsByName::new(&self.objects);
    }
}
