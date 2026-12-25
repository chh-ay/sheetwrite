//! Each sheet of a linked workbook is a store sheet that is not a tab: formulas read it as they
//! read local sheets, but SHEETS, 3-D spans and the tab order do not see it.

use super::names::NameScope;
use super::CellStore;
use crate::calc::sheet_name_key;
use crate::sheet_handle::SheetHandle;

impl CellStore {
    /// Fails when the sheet is too large to hold.
    pub fn new_external_sheet(
        &mut self,
        book: &str,
        sheet: &str,
        n_cols: usize,
        row_count: usize,
    ) -> Result<u32, String> {
        let name = format!("[{book}]{sheet}");
        if let Some(existing) = self.tabs.called(&name) {
            return Ok(existing.raw());
        }

        let handle = self.try_add_sheet(n_cols, row_count)?;
        self.tabs.link(handle, name.clone(), sheet_name_key(&name));
        let affected = self.bind_pending_sheet_formulas(&name);
        if self.bind_names_awaiting_sheet(&name) {
            self.recompute_all_sheets();
        } else if !affected.is_empty() {
            self.recompute_with_volatile_sheets(affected);
        }

        Ok(handle.raw())
    }

    pub fn remove_external_sheet(&mut self, book: &str, sheet: &str) -> bool {
        let key = sheet_name_key(&format!("[{book}]{sheet}"));
        let Some(&handle) = self.tabs.by_name().get(&key) else {
            return false;
        };

        // Unlink first, so removing the sheet leaves no reference to turn
        // into #REF! text.
        self.unlink_sheets(&[handle]);
        self.remove_sheet(handle.raw())
    }
}

impl CellStore {
    /// Formulas and names that read these sheets keep their text and wait for them, in one walk
    /// for all sheets.
    fn unlink_sheets(&mut self, gone: &[SheetHandle]) {
        let mut affected = Vec::new();
        for (formula_sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if !self.tabs.is_live(formula_sheet) {
                continue;
            }

            let mut changed = false;
            let names = NameScope::new(&self.bindings, formula_sheet);
            data.formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| {
                    changed |= entry.unlink_sheets(gone, names, self.tabs.names());
                });
            if changed {
                data.formulas.mark_all_dirty();
                affected.push(formula_sheet);
            }
        }

        if !affected.is_empty() {
            self.graph.invalidate();
        }

        let changed_names = self.unlink_names(gone);
        if !changed_names.is_empty() {
            self.rebind_name_users(&changed_names);
            self.recompute_all_sheets();
        } else if !affected.is_empty() {
            self.recompute_with_volatile_sheets(affected);
        }
    }
}
