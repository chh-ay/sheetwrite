use std::cmp::Ordering;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Axis, Shift};

use crate::ids::SheetId;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, MadeBy, MovedCells};
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::record::{Fields, Input, ObjectWriter, Record};
use crate::sorted_positions::sorted_positions;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectKey {
    pub scope: ObjectScope,
    pub object_type: ObjectType,
    pub id: ObjectId,
}

impl ObjectKey {
    #[must_use]
    pub fn is_on(&self, sheet_id: &SheetId) -> bool {
        matches!(&self.scope, ObjectScope::Sheet(id) if id == sheet_id)
    }

    pub(crate) fn is_in(&self, scope: &ObjectScope, object_type: ObjectType) -> bool {
        self.object_type == object_type && self.scope == *scope
    }

    #[must_use]
    pub fn of(object: &DocumentObject, scope: &ObjectScope) -> Self {
        Self {
            scope: scope.clone(),
            object_type: object.object_type(),
            id: object.id().clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectChange {
    /// In place of the object with its id, if there is one.
    Put {
        scope: ObjectScope,
        object: DocumentObject,
    },
    Remove(ObjectKey),
}

/// `None` for an object that goes.
pub(crate) type ChangedObject = (ObjectKey, Option<SharedObject>);

/// Objects as they are afterwards. They change together, so two notes can trade
/// places. In the order of the keys, each of them once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectChanges(Vec<ChangedObject>);

impl ObjectChanges {
    /// As many cells as a column has: no set of changes needs more.
    pub const COUNT_MAX: usize = usize_from_u32(Axis::Row.length());

    /// `None` when the list changes one object twice, or one that its type
    /// can't have there, such as a note without a sheet.
    #[must_use]
    pub fn new(list: Vec<ObjectChange>) -> Option<Self> {
        let mut changes = Vec::with_capacity(list.len());
        for change in list {
            let entry = match change {
                ObjectChange::Put { scope, object } => {
                    (ObjectKey::of(&object, &scope), Some(object.into()))
                }
                ObjectChange::Remove(key) => (key, None),
            };

            if !entry.0.object_type.can_be_on(&entry.0.scope) {
                return None;
            }

            changes.push(entry);
        }

        if !is_in_order(&changes) {
            let order = sorted_positions(changes.len(), &|one, other| {
                changes[one].0.cmp(&changes[other].0)
            });
            changes = order.into_iter().map(|at| changes[at].clone()).collect();
        }

        is_in_order(&changes).then_some(Self(changes))
    }

    #[must_use]
    pub fn of_one(scope: &ObjectScope, object: DocumentObject) -> Self {
        Self(vec![(ObjectKey::of(&object, scope), Some(object.into()))])
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ObjectKey, Option<&DocumentObject>)> {
        self.0.iter().map(|(key, object)| (key, object.as_deref()))
    }

    /// `None` when the object doesn't change.
    pub(crate) fn get(&self, key: &ObjectKey) -> Option<&Option<SharedObject>> {
        let place = self.place(key).ok()?;
        self.0.get(place).map(|(_, object)| object)
    }

    pub(crate) const fn as_mut_slice(&mut self) -> &mut [ChangedObject] {
        self.0.as_mut_slice()
    }

    /// Adds a change whose key comes after all others.
    pub(crate) fn push(&mut self, key: ObjectKey, object: Option<SharedObject>) {
        debug_assert!(
            self.0.last().is_none_or(|(last, _)| *last < key),
            "the keys are in order"
        );
        self.0.push((key, object));
    }

    /// In place of the change with this key, if there is one.
    pub(crate) fn insert(&mut self, key: ObjectKey, object: Option<SharedObject>) {
        match self.place(&key) {
            Ok(place) => self.0[place].1 = object,
            Err(place) => self.0.insert(place, (key, object)),
        }
    }

    /// The same changes, but these objects go.
    #[must_use]
    pub fn removing(mut self, keys: Vec<ObjectKey>) -> Self {
        for key in keys {
            self.insert(key, None);
        }
        self
    }

    pub(crate) fn remove(&mut self, key: &ObjectKey) {
        if let Ok(place) = self.place(key) {
            self.0.remove(place);
        }
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(&ObjectKey, Option<&SharedObject>) -> bool) {
        self.0.retain(|(key, object)| keep(key, object.as_ref()));
    }

    /// Both together. An object that is in both stays as it is here.
    #[must_use]
    pub fn joined_with(self, others: Self) -> Self {
        if self.is_empty() {
            return others;
        }

        let mut all = Vec::with_capacity(self.0.len() + others.0.len());
        let mut rest = others.0.into_iter().peekable();
        for entry in self.0 {
            while let Some(other) = rest.next_if(|(key, _)| *key < entry.0) {
                all.push(other);
            }

            rest.next_if(|(key, _)| *key == entry.0);
            all.push(entry);
        }

        all.extend(rest);
        Self(all)
    }

    /// Goes through the objects that change in one of the two, in order.
    pub(crate) fn side_by_side(
        &self,
        other: &Self,
        mut visit: impl FnMut(&ObjectKey, [Change<'_>; 2]),
    ) {
        let (mut one_rest, mut other_rest) = (self.0.iter().peekable(), other.0.iter().peekable());
        loop {
            let order = match (one_rest.peek(), other_rest.peek()) {
                (Some((one, _)), Some((another, _))) => one.cmp(another),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => return,
            };

            let from_one = if order.is_le() { one_rest.next() } else { None };
            let from_other = if order.is_ge() {
                other_rest.next()
            } else {
                None
            };
            if let Some((key, _)) = from_one.or(from_other) {
                visit(
                    key,
                    [from_one, from_other].map(|entry| entry.map(|(_, object)| object)),
                );
            }
        }
    }

    fn place(&self, key: &ObjectKey) -> Result<usize, usize> {
        self.0.binary_search_by(|(other, _)| other.cmp(key))
    }

    /// These changes after a later edit of one sheet, as an undo step needs them
    /// once a peer has moved its cells. Objects follow as they do in the document.
    /// A change whose cells are gone goes, and so does one that the edit refuses.
    #[must_use]
    pub fn after_shift(self, sheet_id: &SheetId, shift: Shift) -> Self {
        let moved = MovedCells::on_sheet(sheet_id, shift).made_by(MadeBy::Peer);
        let mut after = Self::default();

        for (key, change) in self.0 {
            let Some(object) = change else {
                after.push(key, None);
                continue;
            };

            let followed = match object.after_move(&key.scope, &moved) {
                AfterMove::Same => Some(object),
                AfterMove::Changed { on_own_sheet, .. } => on_own_sheet.map(SharedObject::from),
                AfterMove::Refused(_) => None,
            };

            if followed.is_some() {
                after.push(key, followed);
            }
        }

        after
    }

    /// The types of the objects that change, each once.
    pub(crate) fn object_types(&self) -> Vec<ObjectType> {
        let mut object_types = Vec::new();
        for of_one_list in self.0.chunk_by(|(one, _), (next, _)| {
            one.object_type == next.object_type && one.scope == next.scope
        }) {
            let object_type = of_one_list.first().map(|(key, _)| key.object_type);
            object_types.extend(object_type.filter(|known| !object_types.contains(known)));
        }
        object_types
    }

    /// The scopes in which objects of this type change, each once.
    pub(crate) fn scopes(&self, object_type: ObjectType) -> Vec<&ObjectScope> {
        let keys = self.0.iter().map(|(key, _)| key);
        let mut scopes: Vec<_> = keys
            .filter(|key| key.object_type == object_type)
            .map(|key| &key.scope)
            .collect();
        scopes.dedup();
        scopes
    }

    pub(crate) fn keys<'a>(
        &'a self,
        scope: &'a ObjectScope,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &'a ObjectKey> {
        self.0
            .iter()
            .map(|(key, _)| key)
            .filter(move |key| key.is_in(scope, object_type))
    }
}

/// What becomes of an object in one of two lists of changes: `None` when it isn't
/// in that list, `Some(None)` when it goes.
pub(crate) type Change<'a> = Option<&'a Option<SharedObject>>;

fn is_in_order(changes: &[ChangedObject]) -> bool {
    changes.windows(2).all(|pair| pair[0].0 < pair[1].0)
}

/// `{"type":"note","sheetId":"s1","put":{…}}` or
/// `{"type":"note","sheetId":"s1","remove":"n1"}`. Without a sheet, the object
/// belongs to the workbook.
impl Record for ObjectChange {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["type", "sheetId", "put", "remove"]);
        let object_type: ObjectType = fields.field("type");
        let sheet_id: Option<SheetId> = fields.field("sheetId");
        let scope = sheet_id.map_or(ObjectScope::Workbook, ObjectScope::Sheet);
        if !object_type.can_be_on(&scope) {
            fields.refuse("sheetId");
        }

        // With both, the change is refused below.
        let removed_id: Option<ObjectId> = fields.field("remove");
        match removed_id {
            Some(id) if !fields.has("put") => Self::Remove(ObjectKey {
                scope,
                object_type,
                id,
            }),
            removed => {
                if removed.is_some() {
                    input.refuse();
                }

                Self::Put {
                    scope,
                    object: DocumentObject::read_field(&fields, object_type, "put"),
                }
            }
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Put { scope, object } => {
                write_change(out, scope, object.object_type(), Ok(object));
            }
            Self::Remove(key) => write_change(out, &key.scope, key.object_type, Err(&key.id)),
        }
    }
}

fn write_change(
    out: &mut String,
    scope: &ObjectScope,
    object_type: ObjectType,
    object_or_removed_id: Result<&DocumentObject, &ObjectId>,
) {
    let mut writer = ObjectWriter::open(out);
    writer.field("type", &object_type);
    if let ObjectScope::Sheet(sheet_id) = scope {
        writer.field("sheetId", sheet_id);
    }

    match object_or_removed_id {
        Ok(object) => object.write_field(&mut writer, "put"),
        Err(id) => writer.field("remove", id),
    }

    writer.close();
}

/// A list, in the order of the keys.
impl Record for ObjectChanges {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let list = input.list(Self::COUNT_MAX);
        input.checked(Self::new(list), Self::default)
    }

    fn write(&self, out: &mut String) {
        out.push('[');
        for (position, (key, object)) in self.iter().enumerate() {
            if position > 0 {
                out.push(',');
            }

            let object_or_removed_id = object.ok_or(&key.id);
            write_change(out, &key.scope, key.object_type, object_or_removed_id);
        }

        out.push(']');
    }
}

#[cfg(test)]
mod tests;
