//! What is left of changes when somebody else has changed the document since.

use super::DocumentChanges;
use crate::ids::{ObjectScope, SheetId};
use crate::sheet_settings::SettingsChange;
use crate::tabs::TabChange;
use crate::workbook_settings::WorkbookChange;

impl DocumentChanges {
    pub(crate) fn adds_sheet(&self, sheet_id: &SheetId) -> bool {
        let mut added = self.tabs.iter().filter_map(TabChange::added_tab);
        added.any(|tab| tab.sheet_id == *sheet_id)
    }

    pub(crate) fn removes_sheet(&self, sheet_id: &SheetId) -> bool {
        let mut tabs = self.tabs.iter();
        tabs.any(|tab| matches!(tab, TabChange::Remove { sheet_id: gone } if gone == sheet_id))
    }

    /// What is left for the workbook when the sheet is gone. The tabs are the caller's.
    pub(crate) fn without_sheet(&self, gone: Option<&SheetId>) -> Self {
        let mut left = self.clone();
        let Some(sheet_id) = gone else {
            return left;
        };

        let is_on_it =
            |scope: &ObjectScope| matches!(scope, ObjectScope::Sheet(own) if own == sheet_id);
        left.settings.retain(|(own, _)| own != sheet_id);
        left.objects.retain(|key, _| !is_on_it(&key.scope));
        left.patches.retain(|patch| !is_on_it(patch.scope()));
        left
    }

    /// What somebody else set on the sheet stays theirs. Returns whether something of this
    /// is left out for that.
    pub(crate) fn leave_out_settings(
        &mut self,
        sheet_id: &SheetId,
        theirs: &SettingsChange,
    ) -> bool {
        let mut has_left_out = false;
        let settings = std::mem::take(&mut self.settings).into_iter();
        let left = settings.filter_map(|(sheet, own)| {
            if sheet != *sheet_id {
                return Some((sheet, own));
            }
            let rest = own.without_fields_of(theirs);
            has_left_out |= rest.as_ref() != Some(&own);
            Some((sheet, rest?))
        });
        self.settings = left.collect();
        has_left_out
    }

    pub(crate) fn leave_out_of_workbook(&mut self, theirs: &WorkbookChange) -> bool {
        let count = self.workbook.len();
        let is_same_setting =
            |own: &WorkbookChange| std::mem::discriminant(own) == std::mem::discriminant(theirs);
        self.workbook.retain(|own| !is_same_setting(own));
        self.workbook.len() < count
    }
}
