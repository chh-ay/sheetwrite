//! Finds the objects that an edit of a sheet can change, without a look at those
//! that have nothing to do with it.

use std::rc::Rc;

use sheetwrite_base::CellPos;

use super::sorted_blocks::SortedBlocks;
use super::ObjectList;
use crate::areas::Areas;
use crate::defined_name::NameTarget;
use crate::formula::{FormulaReferences, ReferenceFromCell};
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::ObjectKey;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;

/// The references of each formula of an object, in the order of
/// `FollowsCells::with_formulas`, seen from the cell it is written for. `None`
/// for an object without formulas.
pub(crate) type ObjectReferences = Option<Rc<[Vec<ReferenceFromCell>]>>;

/// Kept while the objects stay. A formula is read again only when its object has
/// changed, or when another sheet can have the name that it uses.
#[derive(Clone, Debug, Default)]
pub(super) struct ObjectsByNamedSheet {
    /// In the order of the keys.
    read: SortedBlocks<ReadObject>,
    /// The objects that name a sheet other than their own, by sheet and key.
    elsewhere: SortedBlocks<(SheetId, ObjectKey)>,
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

/// The edits that can change objects of a type when cells move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConcernedBy {
    ItsOwnSheet,
    /// Also the sheets that it names in a formula or a name.
    NamedSheets,
    AnySheet,
}

pub(super) const fn concerned_by(object_type: ObjectType) -> ConcernedBy {
    match object_type {
        ObjectType::Note
        | ObjectType::Link
        | ObjectType::Merge
        | ObjectType::SpillHolder
        | ObjectType::Table => ConcernedBy::ItsOwnSheet,
        ObjectType::ProtectedRange
        | ObjectType::ValidationRule
        | ObjectType::ConditionalFormat
        | ObjectType::DefinedName => ConcernedBy::NamedSheets,
        ObjectType::NamedView
        | ObjectType::Picture
        | ObjectType::SparklineGroup
        | ObjectType::Chart
        | ObjectType::Slicer
        | ObjectType::Timeline
        | ObjectType::DashboardItem
        | ObjectType::Relationship
        | ObjectType::Measure
        | ObjectType::CalculatedColumn
        | ObjectType::DateTable
        | ObjectType::Hierarchy
        | ObjectType::StoredTable
        | ObjectType::SavedQuery
        | ObjectType::Pivot => ConcernedBy::AnySheet,
    }
}

const fn can_name_sheets(object_type: ObjectType) -> bool {
    matches!(concerned_by(object_type), ConcernedBy::NamedSheets)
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
        self.read_object(key)?.references.clone()
    }

    fn read_object(&self, key: &ObjectKey) -> Option<&ReadObject> {
        let mut from_key = self.read.from(&|object| object.key < *key);
        from_key.next().filter(|object| object.key == *key)
    }

    /// The ids of the objects of a list that name this sheet, which isn't theirs.
    pub(super) fn naming<'k>(
        &'k self,
        sheet_id: &'k SheetId,
        list: &'k ObjectList,
    ) -> impl Iterator<Item = &'k ObjectId> {
        let wanted = (sheet_id, &list.scope, list.object_type);

        self.elsewhere
            .from(&|entry| list_of(entry) < wanted)
            .take_while(move |entry| list_of(entry) == wanted)
            .map(|(_, key)| &key.id)
    }

    pub(super) fn update(&mut self, lists: &[ObjectList], formulas: &dyn FormulaReferences) {
        if !self.is_current {
            self.is_current = true;
            self.unread = lists
                .iter()
                .filter(|list| can_name_sheets(list.object_type))
                .flat_map(|list| {
                    let objects = list.objects.iter();
                    objects.map(|object| ObjectKey::of(object, &list.scope))
                })
                .collect();
        }

        for key in std::mem::take(&mut self.unread) {
            self.drop_one(&key);
            if let Some(object) = object_of(lists, &key) {
                self.add(ReadObject::new(key, object, formulas));
            }
        }
    }

    fn add(&mut self, new: ReadObject) {
        for sheet_id in &new.named_sheets {
            let entry = (sheet_id.clone(), new.key.clone());
            self.elsewhere.insert(entry, Ord::cmp);
        }

        self.read.insert(new, |one, other| one.key.cmp(&other.key));
    }

    fn drop_one(&mut self, key: &ObjectKey) {
        let Some(old) = self.read_object(key) else {
            return;
        };

        for sheet_id in old.named_sheets.clone() {
            let entry = (sheet_id, key.clone());
            self.elsewhere.remove(&|other| other.cmp(&entry), &|_| true);
        }

        self.read.remove(&|object| object.key.cmp(key), &|_| true);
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
