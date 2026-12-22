//! The export that sets the rows a sheet's view hides, and the recalculation
//! of the formulas that read them.

use super::CellStore;
use crate::sheet_handle::SheetHandle;
use crate::types::{CellKey, FormulaEntry};

impl CellStore {
    pub fn set_row_visibility(
        &mut self,
        sheet: u32,
        manual: &[u32],
        kept: Option<Vec<u32>>,
    ) -> bool {
        let handle = SheetHandle::from_raw(sheet);
        if !self.is_live(handle) {
            return false;
        }
        let data = &mut self.sheets[handle];
        let Ok(row_count) = u32::try_from(data.cells.row_count()) else {
            return false;
        };

        match data
            .visibility
            .replace_kept(manual, kept.as_deref(), row_count)
        {
            None => return false,
            Some(false) => return true,
            Some(true) => {}
        }

        let seeds = self.mark_hidden_row_readers_dirty(handle);
        let is_batch_open = self.active_mutation_revision.is_some() || self.loading_page > 0;
        if !seeds.is_empty() && !is_batch_open {
            self.recompute_seed_sheets(&seeds);
        }
        true
    }

    pub fn reads_row_visibility(&self) -> bool {
        self.formula_slots.has_subtotals() || self.conditional_rules.has_formula_rules()
    }
}

impl CellStore {
    /// Marks the SUBTOTAL and AGGREGATE formulas that read `sheet` dirty and
    /// returns the sheets that hold them. A volatile formula can reach any
    /// sheet through OFFSET or INDIRECT, so it counts as a reader.
    fn mark_hidden_row_readers_dirty(&mut self, sheet: SheetHandle) -> Vec<SheetHandle> {
        let reads_sheet = |entry: &FormulaEntry| {
            entry.volatile()
                || entry.reads.ranges.iter().any(|range| range.sheet == sheet)
                || entry.reads.cells.iter().any(|cell| cell.sheet == sheet)
        };

        let mut seeds = Vec::new();
        for (holder, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let Some(keys) = data.formulas.subtotal_keys(&self.formula_slots) else {
                continue;
            };
            let readers: Vec<CellKey> = keys
                .filter(|&key| {
                    data.formulas
                        .get(key, &self.formula_slots)
                        .is_some_and(reads_sheet)
                })
                .collect();
            if readers.is_empty() {
                continue;
            }

            data.formulas.mark_cells_dirty(readers);
            seeds.push(holder);
        }
        seeds
    }
}
