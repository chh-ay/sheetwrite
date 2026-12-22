//! The cached values of linked workbooks. Each sheet of a link is a store
//! sheet that is not a tab: formulas read it through `[Book.xlsx]Sheet`
//! references, with the same cell storage, range reads and dependency
//! tracking as local sheets, but SHEETS, 3-D spans and the tab order do not
//! see it.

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
        if let Some(&existing) = self.sheet_lookup.get(&sheet_name_key(&name)) {
            return Ok(existing.raw());
        }

        // Fix the tab order as it is before the add: a link sheet is not a
        // tab, so it must stay out of that order.
        let tabs = self.tab_order().into_owned();
        let handle = self.try_add_sheet(n_cols, row_count)?;
        self.sheet_order = Some(Box::new(tabs));
        let key = sheet_name_key(&name);
        self.sheet_lookup.insert(key.clone(), handle);
        self.sheet_names[handle] = name;
        self.relink_external_sheet(&key, Some(handle));

        Ok(handle.raw())
    }

    pub fn remove_external_sheet(&mut self, book: &str, sheet: &str) -> bool {
        let key = sheet_name_key(&format!("[{book}]{sheet}"));
        let Some(&handle) = self.sheet_lookup.get(&key) else {
            return false;
        };

        // Unlink first, so removing the sheet leaves no reference to turn
        // into #REF! text.
        self.relink_external_sheet(&key, None);
        self.remove_sheet(handle.raw())
    }
}

impl CellStore {
    /// Point every formula reference to the linked sheet `key` at `handle`,
    /// or back to an unresolved reference, and recalculate those formulas.
    fn relink_external_sheet(&mut self, key: &str, handle: Option<SheetHandle>) {
        let mut affected = Vec::new();
        for (formula_sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            if !self.sheet_alive[formula_sheet] {
                continue;
            }

            let mut changed = false;
            let names = NameScope::new(&self.bindings, formula_sheet);
            data.formulas
                .rewrite_entries(&mut self.formula_slots, |_, entry| {
                    changed |= entry.relink_sheet(key, handle, names, &self.sheet_names);
                });
            if changed {
                data.formulas.mark_all_dirty();
                affected.push(formula_sheet);
            }
        }

        if !affected.is_empty() {
            self.graph.invalidate();
            self.recompute_with_volatile_sheets(affected);
        }
    }
}
