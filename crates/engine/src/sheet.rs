//! One sheet: physical cells, formula sources, spill ownership and hidden
//! rows, coordinated so that source writes detach spills and dirty the
//! formulas that read them.

use crate::calc::{inserted_or_removed, AxisEdit};
use crate::cells::{CellStorage, PagedShape, SourceCell};
use crate::change::LostSources;
use crate::convert::usize_from_u32;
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
use sheetwrite_base::shift::Lines;
use sheetwrite_base::Axis;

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
        (FormulaError::from_calculated_or_value_error(payload), kind)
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

    /// Inserts blank `lines` of this sheet (`names.sheet`), or removes them.
    /// The formulas move only after the cells did; on error nothing changes.
    /// The caller keeps the change inside the sheet.
    pub(crate) fn shift_lines(
        &mut self,
        lines: Lines,
        inserted: bool,
        names: NameScope<'_>,
        slots: &mut FormulaStore,
        lost: &mut LostSources<'_>,
    ) -> Result<(), String> {
        let (first, count) = (lines.first, lines.count.get());
        let (start, size) = (usize_from_u32(first), usize_from_u32(count));
        match (lines.axis, inserted) {
            (Axis::Row, true) => self.cells.insert_rows(start, size)?,
            (Axis::Row, false) => self.cells.delete_rows(start, size)?,
            (Axis::Column, true) => self.cells.insert_cols(start, size)?,
            (Axis::Column, false) => self.cells.delete_cols(start, size)?,
        }
        let edit = AxisEdit {
            shift: inserted_or_removed(lines, inserted),
            formula_sheet: names.sheet,
            edited_sheet: names.sheet,
        };
        self.formulas.shift_lines(&edit, names, slots, lost);
        match (lines.axis, inserted) {
            (Axis::Row, true) => self.visibility.insert_rows(first, count),
            (Axis::Row, false) => self.visibility.delete_rows(first, count),
            (Axis::Column, _) => {}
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
