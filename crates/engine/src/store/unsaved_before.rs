//! Which cells were unsaved before a transaction. When one of its operations is
//! refused, the host takes the others back, and the same cells are unsaved again.

use sheetwrite_document::SheetId;

use super::CellStore;
use crate::cells::UnsavedCell;
use crate::sheet_handle::SheetHandle;

/// Of one sheet with a data source.
#[derive(Debug)]
struct SheetBefore {
    sheet_id: SheetId,
    unsaved: Vec<UnsavedCell>,
    unsaved_max: usize,
}

#[derive(Debug, Default)]
pub(super) struct UnsavedBefore {
    sheets: Vec<SheetBefore>,
    is_rolling_back: bool,
}

impl CellStore {
    /// Replaces what the last call kept.
    pub fn keep_unsaved_cells(&mut self) {
        self.unsaved_before.sheets.clear();

        for sheet in SheetHandle::all(&self.sheets) {
            let cells = &self.sheets[sheet].cells;
            // Only a sheet with a data source waits for its cells to be saved.
            if let (Some(sheet_id), Some(unsaved_max)) =
                (self.tabs.id(sheet), cells.unsaved_cells_max())
            {
                self.unsaved_before.sheets.push(SheetBefore {
                    sheet_id: sheet_id.clone(),
                    unsaved: cells.unsaved_cells(),
                    unsaved_max,
                });
            }
        }
    }

    pub fn forget_unsaved_cells(&mut self) {
        self.unsaved_before = UnsavedBefore::default();
    }

    /// Until [`Self::end_rollback`], any number of cells can be unsaved: a cell that is
    /// taken back was written, so it counts as unsaved for the moment.
    pub fn begin_rollback(&mut self) {
        self.unsaved_before.is_rolling_back = true;
        for data in self.sheets.iter_mut() {
            data.cells.set_unsaved_cells_max(usize::MAX);
        }
    }

    /// The cells hold what they held at [`Self::keep_unsaved_cells`], and the same ones
    /// are unsaved again.
    pub fn end_rollback(&mut self) {
        let before = std::mem::take(&mut self.unsaved_before);

        for sheet_before in before.sheets {
            // The rollback of a removed sheet has given it another handle.
            if let Some(sheet) = self.tabs.with_id(&sheet_before.sheet_id) {
                let cells = &mut self.sheets[sheet].cells;
                cells.restore_unsaved(&sheet_before.unsaved);
                cells.set_unsaved_cells_max(sheet_before.unsaved_max);
            }
        }
    }

    pub(super) const fn is_rolling_back(&self) -> bool {
        self.unsaved_before.is_rolling_back
    }
}

#[cfg(test)]
mod tests;
