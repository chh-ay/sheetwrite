//! One sheet: physical cells, formula sources, spill ownership and hidden
//! rows, coordinated so that source writes detach spills and dirty the
//! formulas that read them.

use crate::cells::{CellStorage, PagedShape, SourceCell};
use crate::formula_slots::FormulaStore;
use crate::graph::SheetFormulas;
use crate::memory::StoreMemoryStats;
use crate::row_visibility::RowVisibility;
use crate::spill::SpillState;
use crate::store::names::NameScope;
use crate::transfer::Writer;
#[cfg(any(target_arch = "wasm32", test))]
use crate::transfer::{Reader, TransferResult};
use crate::types::{CellKey, FormulaEntry, FormulaError, KIND_ERROR, KIND_STRING};

pub(crate) struct SheetData {
    pub(crate) cells: CellStorage,
    pub(crate) formulas: SheetFormulas,
    pub(crate) spill: SpillState,
    pub(crate) visibility: RowVisibility,
}

impl SheetData {
    /// A sheet with no rows or columns, as a removed sheet's slot keeps.
    pub(crate) fn empty() -> Self {
        Self::with_cells(CellStorage::empty())
    }

    /// The error stored as `payload` at (`row`, `column`) and its window kind:
    /// `KIND_ERROR` for a typed constant, which paints its text even when it
    /// is `#GETTING_DATA`, else `KIND_STRING`, as a formula's result, which
    /// paints a loading bar for `#GETTING_DATA`.
    pub(crate) fn stored_error(
        &self,
        row: usize,
        column: usize,
        payload: u64,
    ) -> (FormulaError, u8) {
        let typed = self.cells.source_kind_at(self.cells.index(row, column)) == KIND_ERROR;
        let kind = if typed { KIND_ERROR } else { KIND_STRING };
        (FormulaError::of_payload(payload), kind)
    }

    pub(crate) fn try_new(n_cols: usize, row_count: usize) -> Result<Self, String> {
        Ok(Self::with_cells(CellStorage::try_new(n_cols, row_count)?))
    }

    /// A sheet in local pages from the start, for a sheet that would take the
    /// workbook past its dense-cell limit. The store checks the local limit.
    pub(crate) fn try_new_local(n_cols: usize, row_count: usize) -> Result<Self, String> {
        Ok(Self::with_cells(CellStorage::try_new_local(
            n_cols, row_count,
        )?))
    }

    pub(crate) fn new_paged(shape: PagedShape) -> Result<Self, String> {
        Ok(Self::with_cells(CellStorage::new_paged(shape)?))
    }

    fn with_cells(cells: CellStorage) -> Self {
        Self {
            cells,
            formulas: SheetFormulas::default(),
            spill: SpillState::default(),
            visibility: RowVisibility::default(),
        }
    }

    pub(crate) fn persisted_coordinates(&self) -> Vec<CellKey> {
        let mut coordinates = self.cells.persisted_coordinates();
        coordinates.extend(self.formulas.keys());
        coordinates.sort_unstable();
        coordinates.dedup();
        coordinates
    }

    #[inline]
    pub(crate) fn write_cell(
        &mut self,
        row: usize,
        column: usize,
        cell: SourceCell,
        dirty_revision: Option<u64>,
    ) -> bool {
        if let Some(revision) = dirty_revision {
            if !self.cells.prepare_dirty_cells(&[(row, column)], revision) {
                return false;
            }
        }
        self.prepare_cell_write(row, column);
        self.cells.write_cell(row, column, cell, dirty_revision)
    }

    pub(crate) fn hydrate_cell(&mut self, row: usize, column: usize, cell: SourceCell) -> bool {
        if !self.cells.hydrate_cell(row, column, cell) {
            return false;
        }
        self.prepare_cell_write(row, column);
        true
    }

    /// Detach a direct write from any spill and dirty every attempted spill
    /// whose destination includes this cell.
    #[inline]
    fn prepare_cell_write(&mut self, row: usize, column: usize) {
        // No spill metadata means nothing to detach, invalidate or enqueue; the
        // hash probes would only pay for empty-map lookups on every write.
        if self.spill.is_empty() {
            return;
        }

        if let (Ok(cell_row), Ok(cell_col)) = (u32::try_from(row), u32::try_from(column)) {
            let dirty = self
                .spill
                .detach_source((cell_row, cell_col), &mut self.cells);
            self.formulas.mark_cells_dirty(dirty);
        }
    }

    pub(crate) fn finish_recompute(&mut self) {
        // A sheet without formulas drops stale results. Spill state on such a
        // sheet belongs to a pivot table, whose output and blocked-anchor
        // error are calculated values that must stay.
        if self.formulas.is_empty() && self.spill.is_empty() {
            self.cells.invalidate_derived();
        }

        self.formulas.clear_dirty();
    }

    /// Shift rows `[at, row_count)` down by `count`, opening a blank gap.
    /// Formulas move only after the cells did; on error nothing changes.
    /// The sheet is `names.sheet`, whose formulas read their defined names
    /// through `names`.
    pub(crate) fn insert_rows(
        &mut self,
        names: NameScope<'_>,
        at: usize,
        count: usize,
        slots: &mut FormulaStore,
    ) -> Result<(), String> {
        let clamped_at = at.min(self.cells.row_count());
        self.cells.insert_rows(clamped_at, count)?;
        if count != 0 {
            self.formulas
                .insert_rows(names, clamped_at as u32, count as u32, slots);
            self.visibility.insert_rows(clamped_at as u32, count as u32);
        }
        Ok(())
    }

    /// Delete `count` rows starting at `at`, closing the gap.
    pub(crate) fn delete_rows(
        &mut self,
        names: NameScope<'_>,
        at: usize,
        count: usize,
        slots: &mut FormulaStore,
    ) -> Result<(), String> {
        let extent = self.cells.row_count();
        if count == 0 || at >= extent {
            return Ok(());
        }

        let clamped_count = count.min(extent - at);
        self.cells.delete_rows(at, clamped_count)?;
        self.formulas
            .delete_rows(names, at as u32, clamped_count as u32, slots);
        self.visibility.delete_rows(at as u32, clamped_count as u32);
        Ok(())
    }

    /// Shift columns `[at, n_cols)` right by `count`, opening blank columns.
    pub(crate) fn insert_cols(
        &mut self,
        names: NameScope<'_>,
        at: usize,
        count: usize,
        slots: &mut FormulaStore,
    ) -> Result<(), String> {
        let clamped_at = at.min(self.cells.n_cols());
        self.cells.insert_cols(clamped_at, count)?;
        if count != 0 {
            self.formulas
                .insert_cols(names, clamped_at as u32, count as u32, slots);
        }
        Ok(())
    }

    /// Delete `count` columns starting at `at`, closing the gap.
    pub(crate) fn delete_cols(
        &mut self,
        names: NameScope<'_>,
        at: usize,
        count: usize,
        slots: &mut FormulaStore,
    ) -> Result<(), String> {
        let extent = self.cells.n_cols();
        if count == 0 || at >= extent {
            return Ok(());
        }

        let clamped_count = count.min(extent - at);
        self.cells.delete_cols(at, clamped_count)?;
        self.formulas
            .delete_cols(names, at as u32, clamped_count as u32, slots);
        Ok(())
    }

    /// On error nothing changes.
    pub(crate) fn resize(
        &mut self,
        columns: bool,
        length: usize,
        slots: &mut FormulaStore,
    ) -> Result<(), String> {
        let old = if columns {
            self.cells.n_cols()
        } else {
            self.cells.row_count()
        };
        match (columns, length.checked_sub(old)) {
            (false, Some(added)) => return self.cells.insert_rows(old, added),
            (true, Some(added)) => return self.cells.insert_cols(old, added),
            (false, None) => self.cells.delete_rows(length, old - length)?,
            (true, None) => self.cells.delete_cols(length, old - length)?,
        }

        let first_removed = u32::try_from(length).unwrap_or(u32::MAX);
        let removed: Vec<_> = self
            .formulas
            .iter(slots)
            .map(|(key, _)| key)
            .filter(|&(row, column)| (if columns { column } else { row }) >= first_removed)
            .collect();
        for key in removed {
            self.formulas.remove(key, slots);
        }
        if !columns {
            let count = u32::try_from(old - length).unwrap_or(u32::MAX);
            self.visibility.delete_rows(first_removed, count);
        }
        Ok(())
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        self.cells.add_memory_stats(stats);
        self.formulas.add_memory_stats(stats);
        self.spill.add_memory_stats(stats);
        self.visibility.add_memory_stats(stats);
    }

    /// Resident state only: an unloaded clean datasource cell stays unloaded.
    /// Formula entries follow through the store's formula codec.
    pub(crate) fn write_transfer(&self, out: &mut Writer) {
        self.cells.write_transfer(out);
        self.formulas.write_transfer(out);
        self.spill.write_transfer(out);
        self.visibility.write_transfer(out);
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        Ok(Self {
            cells: CellStorage::read_transfer(input)?,
            formulas: SheetFormulas::read_transfer(input)?,
            spill: SpillState::read_transfer(input)?,
            visibility: RowVisibility::read_transfer(input)?,
        })
    }
}

pub(crate) fn formula_error_with_entry(
    sheet: &SheetData,
    key: CellKey,
    entry: Option<&FormulaEntry>,
) -> Option<FormulaError> {
    let (row, column) = (key.0 as usize, key.1 as usize);
    sheet
        .cells
        .contains_cell(row, column)
        .then(|| {
            sheet
                .cells
                .calculated_error_at(sheet.cells.index(row, column))
        })
        .flatten()
        .or_else(|| entry.and_then(FormulaEntry::source_error))
}

pub(crate) fn formula_error_at(
    sheet: &SheetData,
    key: CellKey,
    slots: &FormulaStore,
) -> Option<FormulaError> {
    formula_error_with_entry(sheet, key, sheet.formulas.get(key, slots))
}
