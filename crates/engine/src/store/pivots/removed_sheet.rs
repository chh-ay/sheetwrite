//! The pivots of a sheet that is removed, and of one that comes back.

use super::Pivot;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

impl CellStore {
    /// Pivots that read the sheet show `#REF!`. Returns those that the sheet had.
    pub(in crate::store) fn forget_pivot_sheet(&mut self, sheet: SheetHandle) -> Vec<Pivot> {
        let Some(registry) = self.pivots.as_deref_mut() else {
            return Vec::new();
        };
        let forgotten = registry.sheets.remove(&sheet).unwrap_or_default();
        for pivot in registry.pivots_mut() {
            pivot.pending.rebuild = true;
        }
        if registry.sheets.is_empty() && registry.before_edit.is_none() {
            self.pivots = None;
        }

        forgotten
    }

    /// For a sheet whose edit is taken back.
    pub(in crate::store) fn put_pivots_back(&mut self, sheet: SheetHandle, pivots: Vec<Pivot>) {
        if !pivots.is_empty() {
            let registry = self.pivots.get_or_insert_default();
            registry.sheets.insert(sheet, pivots);
        }
    }
}
