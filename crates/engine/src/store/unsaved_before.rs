//! When an operation of a transaction is refused, the host takes the others back, and the same
//! cells are unsaved again. So it is for a list of stored edits, each a transaction of its own.

use sheetwrite_document::{NoRoom, SheetId};

use super::CellStore;
use crate::cells::UnsavedCell;
use crate::sheet_handle::SheetHandle;

/// Of each sheet with a data source.
pub(super) type UnsavedBefore = Vec<(SheetId, Vec<UnsavedCell>)>;

impl CellStore {
    /// Until [`Self::forget_unsaved_cells`] or [`Self::restore_unsaved_cells`], which end the
    /// last call that is still open.
    pub fn keep_unsaved_cells(&mut self) {
        let mut before = UnsavedBefore::new();
        for sheet in SheetHandle::all(&self.sheets) {
            let cells = &self.sheets[sheet].cells;
            // Only a sheet with a data source waits for its cells to be saved.
            if let (Some(sheet_id), true) =
                (self.tabs.id(sheet), cells.unsaved_cells_max().is_some())
            {
                let unsaved = cells.unsaved_cells();
                before.push((sheet_id.clone(), unsaved));
            }
        }
        self.unsaved_before.push(before);
    }

    /// A sheet is over the limit when it has more unsaved cells than it may, and more than at
    /// [`Self::keep_unsaved_cells`].
    pub(super) fn check_unsaved_limit(&self) -> Result<(), NoRoom> {
        let mut kept = self.unsaved_before.last().into_iter().flatten();
        let passed = kept.find_map(|(sheet_id, before)| {
            let sheet = self.tabs.with_id(sheet_id)?;
            let cells = &self.sheets[sheet].cells;
            let unsaved_count = cells.paged_stats()?.dirty_cells;
            let count_max = cells.unsaved_cells_max()?;
            (unsaved_count > count_max.max(before.len())).then_some(count_max)
        });

        passed.map_or(Ok(()), |count_max| Err(NoRoom::UnsavedCells { count_max }))
    }

    pub fn forget_unsaved_cells(&mut self) {
        self.unsaved_before.pop();
    }

    /// The cells hold what they did at [`Self::keep_unsaved_cells`], and the same ones are unsaved
    /// again.
    pub fn restore_unsaved_cells(&mut self) {
        for (sheet_id, unsaved) in self.unsaved_before.pop().into_iter().flatten() {
            // The rollback of a removed sheet has given it another handle.
            if let Some(sheet) = self.tabs.with_id(&sheet_id) {
                self.sheets[sheet].cells.restore_unsaved(&unsaved);
            }
        }
    }
}

#[cfg(test)]
mod tests;
