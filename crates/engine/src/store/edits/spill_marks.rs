//! Marks tell everyone which of two spills that want one cell holds it.

use sheetwrite_base::place::Area;
use sheetwrite_document::cells::SpillHolder;
use sheetwrite_document::document::DocumentObject;
use sheetwrite_document::document::ObjectChange;
use sheetwrite_document::document::ObjectChanges;
use sheetwrite_document::document::ObjectId;
use sheetwrite_document::document::ObjectKey;
use sheetwrite_document::document::ObjectScope;
use sheetwrite_document::document::ObjectType;
use sheetwrite_document::edit::ChangeRefusal;

use crate::calculate::SpillHolderChange;
use crate::store::edits::cell_area::cell_at;
use crate::store::CellStore;

const MARK: ObjectType = ObjectType::SpillHolder;

impl CellStore {
    /// The marks that a calculated own edit still has to add or remove. Each new one has an
    /// id of its own: two people can mark one cell, and each takes back only their mark.
    ///
    /// # Errors
    ///
    /// When they can't be made.
    pub(super) fn marks_of_own_edit(&self) -> Result<Option<ObjectChanges>, ChangeRefusal> {
        let mut list = Vec::new();
        for change in self.missing_spill_holder_changes() {
            let (SpillHolderChange::Mark(key) | SpillHolderChange::RemoveMark(key)) = change;
            // Nobody else has a sheet without an id.
            let Some(sheet_id) = self.tabs.id(key.sheet) else {
                continue;
            };
            let scope = ObjectScope::Sheet(sheet_id.clone());
            let cell = cell_at(key.row, key.column)
                .ok_or(ChangeRefusal::Fault("the cell of a spill's mark"))?;
            match change {
                SpillHolderChange::Mark(_) => {
                    let id = ObjectId::new(&format!("spill-{:x}", self.random.next_seed()))
                        .ok_or(ChangeRefusal::Fault("the id of a spill's mark"))?;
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

        let changes =
            ObjectChanges::new(list).ok_or(ChangeRefusal::Fault("the marks of spills"))?;
        Ok((!changes.is_empty()).then_some(changes))
    }
}

#[cfg(test)]
mod tests;
