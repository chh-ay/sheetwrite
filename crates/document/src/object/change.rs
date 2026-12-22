use std::collections::BTreeMap;

use sheetwrite_base::Shift;

use crate::ids::SheetId;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, MovedCells};
use crate::object::{DocumentObject, ObjectType};
use crate::record::{Fields, Input, ObjectWriter, Record};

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

    pub(crate) fn of(object: &DocumentObject, scope: &ObjectScope) -> Self {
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

/// Objects as they are afterwards; `None` for one that goes. They change
/// together, so two notes can trade places.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectChanges(pub(crate) BTreeMap<ObjectKey, Option<DocumentObject>>);

impl ObjectChanges {
    /// As many cells as a column has: no set of changes needs more.
    pub const COUNT_MAX: usize = 1_048_576;

    /// `None` when the list changes one object twice, one that its type can't
    /// have there, such as a note without a sheet, or ignores the warnings of an
    /// unknown rule.
    #[must_use]
    pub fn new(list: Vec<ObjectChange>) -> Option<Self> {
        let mut changes = Self::default();
        for change in list {
            let (key, object) = match change {
                ObjectChange::Put { scope, object } => {
                    (ObjectKey::of(&object, &scope), Some(object))
                }
                ObjectChange::Remove(key) => (key, None),
            };

            let has_unknown_rule = matches!(
                &object,
                Some(DocumentObject::IgnoredWarnings(ignored)) if ignored.rule().is_none()
            );
            let is_possible = key.object_type.can_be_on(&key.scope) && !has_unknown_rule;
            let is_second = changes.0.insert(key, object).is_some();
            if !is_possible || is_second {
                return None;
            }
        }

        Some(changes)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ObjectKey, Option<&DocumentObject>)> {
        self.0.iter().map(|(key, object)| (key, object.as_ref()))
    }

    /// These changes after a later edit of one sheet, as an undo step needs them
    /// once a peer has moved its cells. Objects follow as they do in the document.
    /// A change whose cells are gone goes, and so does one that the edit refuses.
    #[must_use]
    pub fn after_shift(self, sheet_id: &SheetId, shift: Shift) -> Self {
        let moved = MovedCells::on_sheet(sheet_id, shift);
        let mut after = Self::default();

        for (key, change) in self.0 {
            let Some(object) = change else {
                after.0.insert(key, None);
                continue;
            };

            let followed = match object.after_move(&key.scope, &moved) {
                AfterMove::Same => Some(object),
                AfterMove::Changed { on_own_sheet, .. } => on_own_sheet,
                AfterMove::Refused(_) => None,
            };

            if followed.is_some() {
                after.0.insert(key, followed);
            }
        }

        after
    }

    /// The scopes in which objects of this type change, each once.
    pub(crate) fn scopes(&self, object_type: ObjectType) -> Vec<&ObjectScope> {
        let keys = self.0.keys().filter(|key| key.object_type == object_type);
        let mut scopes: Vec<_> = keys.map(|key| &key.scope).collect();
        scopes.dedup();
        scopes
    }

    pub(crate) fn keys<'a>(
        &'a self,
        scope: &'a ObjectScope,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &'a ObjectKey> {
        self.0
            .keys()
            .filter(move |key| key.is_in(scope, object_type))
    }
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
