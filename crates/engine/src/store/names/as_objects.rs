//! Names as objects of the document, for the steps that take an edit back. It goes once the
//! document holds the names itself.

use sheetwrite_document::{
    ChangeRefusal, DefinedName as NameObject, DocumentObject, Formula, NameTarget as ObjectTarget,
    NameText, ObjectChange, ObjectChanges, ObjectId, ObjectScope, SheetArea,
};

use super::defining::{NameInput, NameTarget};
use super::DefinedName;
use crate::calc::{workbook_name_key, NameId};
use crate::cell_area::area_between;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

const UNKNOWN_NAME: ChangeRefusal = ChangeRefusal::Fault("a defined name as an object");

/// Where it is defined, and any spelling of it.
pub(crate) type LostName = (Option<SheetHandle>, String);

impl CellStore {
    /// The names as they are now.
    pub(in crate::store) fn names_as_objects(
        &self,
        names: &[LostName],
    ) -> Result<ObjectChanges, ChangeRefusal> {
        let objects = names.iter().map(|(scope, name)| {
            let object = self.name_as_object(*scope, name);
            object.ok_or(UNKNOWN_NAME)
        });
        ObjectChanges::new(objects.collect::<Result<_, _>>()?).ok_or(UNKNOWN_NAME)
    }

    /// Returns the names as they were. One that somebody has removed since stays away.
    pub(in crate::store) fn put_names(
        &mut self,
        names: &ObjectChanges,
    ) -> Result<ObjectChanges, ChangeRefusal> {
        let mut before = Vec::new();
        let mut changed = Vec::new();
        for (key, object) in names.iter() {
            let Some(DocumentObject::DefinedName(name)) = object else {
                return Err(UNKNOWN_NAME);
            };
            let scope = match &key.scope {
                ObjectScope::Workbook => None,
                ObjectScope::Sheet(sheet_id) => Some(
                    self.tabs
                        .with_id(sheet_id)
                        .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?,
                ),
            };
            let spelling = name.name.as_str();
            let own_key = workbook_name_key(spelling);
            if self.bindings.names.get(scope, &own_key).is_none() {
                continue;
            }

            before.push(self.name_as_object(scope, spelling).ok_or(UNKNOWN_NAME)?);
            changed.push(self.put_name(scope, name)?);
        }

        self.rebind_name_users(&changed);
        ObjectChanges::new(before).ok_or(UNKNOWN_NAME)
    }

    fn name_as_object(&self, scope: Option<SheetHandle>, name: &str) -> Option<ObjectChange> {
        let key = workbook_name_key(name);
        let id = self.bindings.names.id(&key)?;
        let (spelling, target) = match self.bindings.names.get(scope, &key)? {
            DefinedName::Formula(formula) => {
                let source = Formula::new(&formula.source)?;
                (&formula.name, ObjectTarget::Formula(source))
            }
            DefinedName::Range(range) => {
                let area = area_between(
                    (range.row_start, range.col_start),
                    (range.row_end, range.col_end),
                )?;
                let sheet_id = self.tabs.id(range.sheet)?.clone();
                (
                    &range.name,
                    ObjectTarget::Cells(SheetArea { sheet_id, area }),
                )
            }
        };

        Some(ObjectChange::Put {
            scope: match scope {
                None => ObjectScope::Workbook,
                Some(sheet) => ObjectScope::Sheet(self.tabs.id(sheet)?.clone()),
            },
            object: DocumentObject::DefinedName(NameObject {
                // A name keeps its index as long as the store lives, and so do the steps.
                id: ObjectId::new(&format!("name-{}", id.index()))?,
                name: NameText::new(spelling)?,
                target,
            }),
        })
    }

    fn put_name(
        &mut self,
        scope: Option<SheetHandle>,
        name: &NameObject,
    ) -> Result<NameId, ChangeRefusal> {
        let target = match &name.target {
            ObjectTarget::Formula(formula) => NameTarget::Formula(formula.as_str()),
            ObjectTarget::Cells(cells) => {
                let sheet = self
                    .tabs
                    .with_id(&cells.sheet_id)
                    .ok_or_else(|| ChangeRefusal::NoSuchSheet(cells.sheet_id.clone()))?;
                let (first, last) = (cells.area.first(), cells.area.last());
                NameTarget::Range {
                    sheet: sheet.raw(),
                    corners: [
                        first.row.index(),
                        first.col.index(),
                        last.row.index(),
                        last.col.index(),
                    ]
                    .map(usize_from_u32),
                }
            }
        };
        let input = NameInput {
            name: name.name.as_str(),
            // The workbook has a negative number.
            scope: scope.map_or(-1, |sheet| sheet.raw().cast_signed()),
            target,
        };
        let Ok(id) = self.insert_name(&input) else {
            return Err(UNKNOWN_NAME);
        };
        Ok(id)
    }
}
