//! One sheet: physical cells, formula sources, spill ownership and hidden
//! rows, coordinated so that source writes detach spills and dirty the
//! formulas that read them.

use crate::cells::{CellStorage, PagedShape, SourceCell};
use crate::convert::usize_from_u32;
use crate::formula_slots::FormulaStore;
use crate::graph::SheetFormulas;
use crate::memory::StoreMemoryStats;
use crate::row_visibility::RowVisibility;
use crate::spill::SpillState;
use crate::transfer::Writer;
use crate::transfer::{Reader, TransferResult};
use crate::types::{
    CellKey, FormulaEntry, FormulaError, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER,
    KIND_STRING,
};
use sheetwrite_base::{Axis, Lines};

pub(crate) struct SheetData {
    pub(crate) cells: CellStorage,
    pub(crate) formulas: SheetFormulas,
    pub(crate) spill: SpillState,
    pub(crate) visibility: RowVisibility,
}

/// The window kind of a formula's error. The host paints `#GETTING_DATA` of
/// `KIND_STRING` as a loading bar, so the value of that name, which nothing
/// will replace, goes out as a typed error, which paints its text.
pub(crate) const fn formula_error_kind(error: FormulaError) -> u8 {
    match error {
        FormulaError::GettingData => KIND_ERROR,
        FormulaError::DivZero
        | FormulaError::Ref
        | FormulaError::Num
        | FormulaError::Value
        | FormulaError::Name
        | FormulaError::Na
        | FormulaError::Spill
        | FormulaError::Calc
        | FormulaError::Null
        | FormulaError::Busy
        | FormulaError::Loading
        | FormulaError::Circular => KIND_STRING,
    }
}

impl SheetData {
    /// A sheet with no rows or columns, as a removed sheet's slot keeps.
    pub(crate) fn empty() -> Self {
        Self::with_cells(CellStorage::empty())
    }

    /// The error stored as `payload` at (`row`, `column`) and its window kind:
    /// `KIND_ERROR` for a typed constant, else that of a formula's result.
    pub(crate) fn stored_error(
        &self,
        row: usize,
        column: usize,
        payload: u64,
    ) -> (FormulaError, u8) {
        let error = FormulaError::from_calculated_or_value_error(payload);
        let typed = self.cells.source_kind_at(self.cells.index(row, column)) == KIND_ERROR;
        let kind = if typed {
            KIND_ERROR
        } else {
            formula_error_kind(error)
        };

        (error, kind)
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

    /// The kind and the payload of what the cell shows: its constant, or its
    /// formula's or spill's result. A formula that never got one shows its
    /// error, or 0 as in Excel.
    pub(crate) fn resolved_cell(
        &self,
        row: usize,
        column: usize,
        slots: &FormulaStore,
    ) -> (u8, u64) {
        let index = self.cells.index(row, column);
        let kind = self.cells.kind_at(index);
        if kind != KIND_FORMULA {
            return (kind, self.cells.resolved_payload_at(index));
        }

        self.cells.calculated_cell_at(index).unwrap_or_else(|| {
            let key = (row as u32, column as u32);
            formula_error_at(self, key, slots)
                .map_or((KIND_NUMBER, 0), |error| (KIND_ERROR, error.slot() as u64))
        })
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

    /// Inserts blank `lines`, or removes them. The formulas move only after the
    /// cells did, each to the cell that `relocate` gives; on error nothing
    /// changes. The caller keeps the change inside the sheet.
    pub(crate) fn shift_lines(
        &mut self,
        lines: Lines,
        inserted: bool,
        slots: &mut FormulaStore,
        relocate: impl FnMut(CellKey, &mut FormulaEntry) -> Option<CellKey>,
    ) -> Result<(), String> {
        self.shift_cells(lines, inserted)?;
        self.formulas.move_entries(slots, relocate);

        Ok(())
    }

    /// [`Self::shift_lines`] for lines without formulas at the sheet's end.
    pub(crate) fn shift_cells(&mut self, lines: Lines, inserted: bool) -> Result<(), String> {
        let (first, count) = (lines.first(), lines.count());
        let (start, size) = (usize_from_u32(first), usize_from_u32(count));

        match (lines.axis(), inserted) {
            (Axis::Row, true) => self.cells.insert_rows(start, size)?,
            (Axis::Row, false) => self.cells.delete_rows(start, size)?,
            (Axis::Column, true) => self.cells.insert_cols(start, size)?,
            (Axis::Column, false) => self.cells.delete_cols(start, size)?,
        }

        match (lines.axis(), inserted) {
            (Axis::Row, true) => self.visibility.insert_rows(first, count),
            (Axis::Row, false) => self.visibility.delete_rows(first, count),
            (Axis::Column, _) => {}
        }

        Ok(())
    }

    /// Whether a cell in `lines` holds a value or a formula.
    pub(crate) fn holds_cells_in(&self, lines: Lines) -> bool {
        let inside = usize_from_u32(lines.first())..usize_from_u32(lines.last()) + 1;
        let (rows, mut columns) = match lines.axis() {
            Axis::Row => (inside, 0..self.cells.n_cols()),
            Axis::Column => (0..self.cells.row_count(), inside),
        };

        columns.any(|column| {
            rows.clone().any(|row| {
                let cell = self.cells.index(row, column);
                self.cells.source_kind_at(cell) != KIND_EMPTY
            })
        })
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

    pub(crate) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        Ok(Self {
            cells: CellStorage::read_transfer(input)?,
            formulas: SheetFormulas::read_transfer(input)?,
            spill: SpillState::read_transfer(input)?,
            visibility: RowVisibility::read_transfer(input)?,
        })
    }
}

/// The error that the cell at `key` shows. The result of its formula decides: one
/// that names a missing sheet can still show a value, `IFERROR(Data!A1,5)`. Only a
/// formula that could not be read has its error in `entry`.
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
        .or_else(|| {
            entry
                .filter(|formula| formula.ast.is_none())
                .and_then(FormulaEntry::source_error)
        })
}

pub(crate) fn formula_error_at(
    sheet: &SheetData,
    key: CellKey,
    slots: &FormulaStore,
) -> Option<FormulaError> {
    formula_error_with_entry(sheet, key, sheet.formulas.get(key, slots))
}
