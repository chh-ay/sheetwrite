//! Marks tell everyone which of two spills that want one cell holds it.

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    DocumentObject, ObjectChange, ObjectChanges, ObjectId, ObjectKey, ObjectScope, ObjectType,
    SpillHolder,
};

use crate::cell_area::cell_at;
use crate::eval::SpillHolderChange;
use crate::store::CellStore;

const MARK: ObjectType = ObjectType::SpillHolder;

impl CellStore {
    /// The marks that a calculated own edit still has to add or remove.
    pub(super) fn marks_of_own_edit(&self) -> Option<ObjectChanges> {
        let mut list = Vec::new();
        for change in self.missing_spill_holder_changes() {
            let (SpillHolderChange::Mark(key) | SpillHolderChange::RemoveMark(key)) = change;
            let sheet_id = self.tabs.id(key.sheet)?;
            let scope = ObjectScope::Sheet(sheet_id.clone());
            let cell = cell_at((key.row, key.column))?;
            match change {
                SpillHolderChange::Mark(_) => {
                    let id = self.unused_mark_id(&scope, cell)?;
                    let object = DocumentObject::SpillHolder(SpillHolder { id, cell });
                    list.push(ObjectChange::Put { scope, object });
                }
                SpillHolderChange::RemoveMark(_) => {
                    let here = self.objects_on(sheet_id, MARK, &[Area::new(cell, cell)]);
                    let keys = here.into_iter().map(|mark| ObjectKey::of(mark, &scope));
                    list.extend(keys.map(ObjectChange::Remove));
                }
            }
        }

        ObjectChanges::new(list).filter(|changes| !changes.is_empty())
    }

    /// It comes from the cell, so two people who mark one cell at the same time make one
    /// object. A mark that moved away keeps its id, and the next one here gets another.
    fn unused_mark_id(&self, scope: &ObjectScope, cell: CellPos) -> Option<ObjectId> {
        let (row, column) = (cell.row.index(), cell.col.index());
        (0_u32..)
            .filter_map(|number| ObjectId::new(&format!("spill-{row}-{column}-{number}")))
            .find(|id| {
                let key = ObjectKey {
                    scope: scope.clone(),
                    object_type: MARK,
                    id: id.clone(),
                };
                self.objects.document().objects().object(&key).is_none()
            })
    }
}

#[cfg(test)]
mod tests;
