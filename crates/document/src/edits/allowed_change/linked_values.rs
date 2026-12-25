use super::AllowedChange;
use crate::change::Change;
use crate::document::DocumentChanges;
use crate::ids::ObjectScope;
use crate::linked_workbook::LinkedWorkbook;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::patch::ObjectPatch;
use crate::object_type::ObjectType;

impl AllowedChange {
    /// `patch` gives a linked workbook the content of `other`, which goes. In one change, because
    /// two can't have one name, nor their sheets one id.
    pub(in crate::edits) fn joined_links(patch: ObjectPatch, other: &LinkedWorkbook) -> Self {
        let key = ObjectKey {
            scope: ObjectScope::Workbook,
            object_type: ObjectType::LinkedWorkbook,
            id: other.id.clone(),
        };

        Self::of_this_person(Change::Document(DocumentChanges {
            objects: ObjectChanges::default().removing(vec![key]),
            patches: vec![patch],
            ..DocumentChanges::default()
        }))
    }

    /// The only way into the cells of linked sheets. No lock is about them, so it leaves out
    /// whatever isn't a change of their cells.
    pub(in crate::edits) fn linked_values(
        workbook: &LinkedWorkbook,
        changes: Vec<Change>,
    ) -> Vec<Self> {
        let is_linked = |change: &Change| {
            let on = match change {
                Change::Cells { sheet, .. } => sheet,
                Change::ClearCells(area) => &area.sheet_id,
                Change::Shift { .. }
                | Change::CutToSheet { .. }
                | Change::Permute(_)
                | Change::ScatteredCells { .. }
                | Change::Styles { .. }
                | Change::Document(_) => return false,
            };
            workbook
                .sheets
                .as_slice()
                .iter()
                .any(|sheet| sheet.id == *on)
        };

        changes
            .into_iter()
            .filter(is_linked)
            .map(Self::of_this_person)
            .collect()
    }
}
