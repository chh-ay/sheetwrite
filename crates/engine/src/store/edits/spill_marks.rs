//! Marks tell everyone which of two spills that want one cell holds it.

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    DocumentObject, ObjectChange, ObjectChanges, ObjectId, ObjectKey, ObjectScope, ObjectType,
    SpillHolder,
};

use super::undo_record::cell_at;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

const MARK: ObjectType = ObjectType::SpillHolder;

impl CellStore {
    /// The marks that a calculated own edit still has to add or remove.
    pub(super) fn marks_of_own_edit(&self) -> Option<ObjectChanges> {
        let mut list = Vec::new();
        for &[sheet, row, column, is_needed] in self.missing_spill_holder_changes().as_chunks().0 {
            let sheet_id = self.tabs.id(SheetHandle::from_raw(sheet))?;
            let (scope, cell) = (ObjectScope::Sheet(sheet_id.clone()), cell_at(row, column)?);
            if is_needed == 1 {
                let id = self.unused_mark_id(&scope, cell)?;
                let object = DocumentObject::SpillHolder(SpillHolder { id, cell });
                list.push(ObjectChange::Put { scope, object });
            } else {
                let objects = self.document_objects();
                let here = objects.meeting(&scope, MARK, &[Area::new(cell, cell)]);
                let keys = here.into_iter().map(|mark| ObjectKey::of(mark, &scope));
                list.extend(keys.map(ObjectChange::Remove));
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
                self.document_objects().object(&key).is_none()
            })
    }
}

#[cfg(test)]
mod tests;
