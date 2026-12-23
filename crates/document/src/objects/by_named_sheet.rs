//! Finds the objects that an edit of a sheet can change, without a look at those
//! that have nothing to do with it.

use std::rc::Rc;

use sheetwrite_base::CellPos;

use super::ObjectList;
use crate::areas::Areas;
use crate::defined_name::NameTarget;
use crate::formula::{FormulaReferences, ReferenceFromCell};
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::sorted_positions::sorted_positions;

/// The references of each formula of an object, in the order of
/// `FollowsCells::with_formulas`, seen from the cell it is written for. `None`
/// for an object without formulas.
pub(crate) type ObjectReferences = Option<Rc<[Vec<ReferenceFromCell>]>>;

/// Kept while the objects stay. A formula is read again only when its object has
/// changed, or when another sheet can have the name that it uses.
#[derive(Clone, Debug, Default)]
pub(super) struct ObjectsByNamedSheet {
    /// In the order of the keys.
    read: Vec<ReadObject>,
    /// The objects that name a sheet other than their own, by sheet and key.
    elsewhere: Vec<(SheetId, ObjectKey)>,
    /// Changed since they were read. Some may be gone, some are here twice.
    unread: Vec<ObjectKey>,
    /// Without it, no object was read yet.
    is_current: bool,
}

#[derive(Clone, Debug)]
struct ReadObject {
    key: ObjectKey,
    references: ObjectReferences,
    /// In their order, each once, without the object's own.
    named_sheets: Vec<SheetId>,
}

/// Whether the objects of this type can only be changed by edits of their own
/// sheet and of those that they name in a formula or a name.
pub(super) const fn is_found_by_sheet(object_type: ObjectType) -> bool {
    matches!(
        object_type,
        ObjectType::Note
            | ObjectType::Link
            | ObjectType::Merge
            | ObjectType::ProtectedRange
            | ObjectType::SpillHolder
            | ObjectType::ValidationRule
            | ObjectType::ConditionalFormat
            | ObjectType::Table
            | ObjectType::DefinedName
    )
}

/// Whether objects of this type can name a sheet.
pub(super) const fn can_name_sheets(object_type: ObjectType) -> bool {
    matches!(
        object_type,
        ObjectType::ProtectedRange
            | ObjectType::ValidationRule
            | ObjectType::ConditionalFormat
            | ObjectType::DefinedName
    )
}

impl ObjectsByNamedSheet {
    pub(super) fn has_changed(&mut self, key: &ObjectKey) {
        if self.is_current && can_name_sheets(key.object_type) {
            self.unread.push(key.clone());
        }
    }

    /// Another sheet may have the name that a formula uses.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// Whether nothing has changed since the objects were read.
    pub(super) const fn is_up_to_date(&self) -> bool {
        self.is_current && self.unread.is_empty()
    }

    pub(super) fn references(&self, key: &ObjectKey) -> ObjectReferences {
        let place = self.place(key).ok()?;
        self.read.get(place)?.references.clone()
    }

    /// The ids of the objects of a list that name this sheet, which isn't theirs.
    pub(super) fn naming<'k>(
        &'k self,
        sheet_id: &'k SheetId,
        list: &'k ObjectList,
    ) -> impl Iterator<Item = &'k ObjectId> {
        let wanted = (sheet_id, &list.scope, list.object_type);
        let first = self
            .elsewhere
            .partition_point(|entry| list_of(entry) < wanted);

        self.elsewhere[first..]
            .iter()
            .take_while(move |entry| list_of(entry) == wanted)
            .map(|(_, key)| &key.id)
    }

    pub(super) fn update(&mut self, lists: &[ObjectList], formulas: &dyn FormulaReferences) {
        if !self.is_current {
            self.read_all(lists, formulas);
            return;
        }

        let unread = std::mem::take(&mut self.unread);
        // Each one that changes on its own moves the ones after it.
        if unread.len() > 16 && unread.len() * 16 > self.read.len() {
            self.read_many(&unread, lists, formulas);
        } else {
            for key in &unread {
                self.read_one(key, lists, formulas);
            }
        }
    }

    fn read_all(&mut self, lists: &[ObjectList], formulas: &dyn FormulaReferences) {
        self.read = lists
            .iter()
            .filter(|list| can_name_sheets(list.object_type))
            .flat_map(|list| {
                list.objects.iter().map(|object| {
                    ReadObject::new(ObjectKey::of(object, &list.scope), object, formulas)
                })
            })
            .collect();
        self.unread.clear();
        self.is_current = true;
        self.sort_elsewhere();
    }

    fn read_many(
        &mut self,
        changed: &[ObjectKey],
        lists: &[ObjectList],
        formulas: &dyn FormulaReferences,
    ) {
        let order = sorted_positions(changed.len(), &|one, other| {
            changed.get(one).cmp(&changed.get(other))
        });
        let mut keys: Vec<&ObjectKey> =
            order.into_iter().filter_map(|at| changed.get(at)).collect();
        keys.dedup();

        let mut unchanged = std::mem::take(&mut self.read).into_iter().peekable();
        for key in keys {
            while let Some(object) = unchanged.next_if(|object| object.key < *key) {
                self.read.push(object);
            }

            unchanged.next_if(|object| object.key == *key);
            let object = object_of(lists, key);
            self.read
                .extend(object.map(|now| ReadObject::new(key.clone(), now, formulas)));
        }

        self.read.extend(unchanged);
        self.sort_elsewhere();
    }

    fn read_one(
        &mut self,
        key: &ObjectKey,
        lists: &[ObjectList],
        formulas: &dyn FormulaReferences,
    ) {
        self.drop_one(key);
        let Some(object) = object_of(lists, key) else {
            return;
        };

        let new = ReadObject::new(key.clone(), object, formulas);
        for sheet_id in &new.named_sheets {
            let added = (sheet_id.clone(), key.clone());
            let entry = self.elsewhere.partition_point(|other| *other < added);
            self.elsewhere.insert(entry, added);
        }
        if let Err(place) = self.place(key) {
            self.read.insert(place, new);
        }
    }

    fn drop_one(&mut self, key: &ObjectKey) {
        let Ok(place) = self.place(key) else {
            return;
        };

        for sheet_id in self.read.remove(place).named_sheets {
            if let Ok(entry) = self.elsewhere.binary_search(&(sheet_id, key.clone())) {
                self.elsewhere.remove(entry);
            }
        }
    }

    fn sort_elsewhere(&mut self) {
        let named: Vec<_> = self
            .read
            .iter()
            .flat_map(|object| {
                let sheets = object.named_sheets.iter();
                sheets.map(|sheet_id| (sheet_id, &object.key))
            })
            .collect();
        let order = sorted_positions(named.len(), &|one, other| {
            named.get(one).cmp(&named.get(other))
        });

        self.elsewhere = order
            .into_iter()
            .filter_map(|at| named.get(at))
            .map(|(sheet_id, key)| ((*sheet_id).clone(), (*key).clone()))
            .collect();
    }

    fn place(&self, key: &ObjectKey) -> Result<usize, usize> {
        self.read.binary_search_by(|object| object.key.cmp(key))
    }
}

impl ReadObject {
    fn new(key: ObjectKey, object: &DocumentObject, formulas: &dyn FormulaReferences) -> Self {
        let references = references_of(object, formulas);
        let mut named_sheets: Vec<SheetId> = Vec::new();
        let mut add = |sheet_id: &SheetId| {
            let is_own = matches!(&key.scope, ObjectScope::Sheet(own) if own == sheet_id);
            if let (false, Err(place)) = (is_own, named_sheets.binary_search(sheet_id)) {
                named_sheets.insert(place, sheet_id.clone());
            }
        };

        for reference in references.iter().flat_map(|all| all.iter().flatten()) {
            reference.sheet_id.iter().for_each(&mut add);
        }
        if let DocumentObject::DefinedName(name) = object {
            if let NameTarget::Cells(cells) = &name.target {
                add(&cells.sheet_id);
            }
        }

        Self {
            key,
            references,
            named_sheets,
        }
    }
}

/// The sheet that an object names, and the list that the object is in.
const fn list_of((named, key): &(SheetId, ObjectKey)) -> (&SheetId, &ObjectScope, ObjectType) {
    (named, &key.scope, key.object_type)
}

pub(crate) fn references_of(
    object: &DocumentObject,
    formulas: &dyn FormulaReferences,
) -> ObjectReferences {
    let written_for = if let DocumentObject::ProtectedRange(range) = object {
        range.areas.first_cell()
    } else {
        object.rule_areas().map_or(CellPos::A1, Areas::first_cell)
    };

    let mut references = Vec::new();
    let with_formulas = object.with_formulas(None, &mut |formula| {
        references.push(formulas.references_from(formula, written_for));
        formula.clone()
    });

    with_formulas.is_some().then(|| Rc::from(references))
}

fn object_of<'l>(lists: &'l [ObjectList], key: &ObjectKey) -> Option<&'l DocumentObject> {
    let list = lists
        .binary_search_by(|list| {
            (&list.scope, list.object_type).cmp(&(&key.scope, key.object_type))
        })
        .ok()
        .and_then(|place| lists.get(place))?;
    let place = list.place(&key.id).ok()?;

    list.objects.get(place).map(|object| &**object)
}

#[cfg(test)]
mod random_stories;
#[cfg(test)]
mod tests;
