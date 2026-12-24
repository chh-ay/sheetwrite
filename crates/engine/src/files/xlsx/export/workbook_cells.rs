//! All cells of a workbook as they are when its file is started, whatever happens to the workbook
//! while the file is written.

use std::collections::{BTreeSet, TryReserveError, VecDeque};

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_xlsx::{Error, SheetFault};

use super::taken_cells::{TakenCell, TakenCells};
use super::{ColumnStyle, RowSource};
use crate::convert::u32_from_usize;
use crate::formula_xlsx::FileSpelling;
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::CellKey;

/// Rows that are taken out of the store at once.
const CHUNK_ROWS: usize = 256;

/// The cells come out of the store a few rows at a time. Before the store changes, it has to call
/// [`Self::before_change`], which takes all that are left.
pub struct WorkbookCells {
    pub(super) facts: WorkbookFacts,
    sheets: FxHashMap<u32, SheetCells>,
    state: State,
}

/// What the formulas of all sheets need for their text.
pub(super) struct WorkbookFacts {
    pub(super) spelling: FileSpelling,
    tables: Vec<TableArea>,
    always_calculated: FxHashSet<(u32, CellKey)>,
}

struct TableArea {
    name: String,
    sheet: SheetHandle,
    first: CellKey,
    last: CellKey,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    ReadsStore,
    /// All cells are taken, so the store doesn't matter any more.
    Detached,
    /// The cells didn't fit when the store changed.
    Lost,
}

/// The cells of a sheet that aren't given out yet.
struct SheetCells {
    /// How many cells of its own the sheet has.
    stored: usize,
    /// The columns with cells that aren't taken yet, with the row of the next one.
    waiting: Vec<(usize, usize)>,
    chunks: VecDeque<TakenCells>,
}

impl std::fmt::Debug for WorkbookCells {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorkbookCells")
            .field("sheet_count", &self.sheets.len())
            .finish_non_exhaustive()
    }
}

impl WorkbookCells {
    #[must_use]
    pub fn start(store: &mut CellStore) -> Self {
        let always = store.always_calculated_cells();
        let (cells, _) = always.as_chunks::<3>();
        let tables: Vec<_> = store
            .bindings
            .tables
            .iter()
            .map(|(_, table)| TableArea {
                name: table.name.clone(),
                sheet: table.sheet,
                first: (table.row_start, table.col_start),
                last: (table.row_end, table.col_end),
            })
            .collect();
        let names: Vec<_> = tables.iter().map(|table| table.name.clone()).collect();
        let sheets = SheetHandle::enumerate(store.sheets.iter())
            .map(|(sheet, data)| (sheet.raw(), SheetCells::of(data)))
            .collect();

        Self {
            facts: WorkbookFacts {
                spelling: FileSpelling::new(&names, store.names_by_values()),
                tables,
                always_calculated: cells
                    .iter()
                    .map(|&[sheet, row, column]| (sheet, (row, column)))
                    .collect(),
            },
            sheets,
            state: State::ReadsStore,
        }
    }

    /// Takes every cell that isn't written yet. If memory runs out, the file can't be finished, but
    /// the change goes on.
    pub fn before_change(&mut self, store: &CellStore) {
        if self.state != State::ReadsStore {
            return;
        }

        let mut sheets = self.sheets.iter_mut();
        let taken = sheets
            .try_for_each(|(&sheet, cells)| cells.take_rest(store, SheetHandle::from_raw(sheet)));
        self.state = if taken.is_ok() {
            State::Detached
        } else {
            self.sheets.clear();
            State::Lost
        };
    }

    /// Each style that a cell of the sheet has, by its column. A column can have a format of its
    /// own, so the same style can stand for another format there. They are in order, so that equal
    /// workbooks give equal files.
    #[must_use]
    pub fn column_styles(&self, store: &CellStore, sheet: u32) -> BTreeSet<ColumnStyle> {
        let mut found = BTreeSet::new();
        let Some(cells) = self.sheets.get(&sheet) else {
            return found;
        };

        for chunk in &cells.chunks {
            found.extend(chunk.styles());
        }
        let Some(data) = store.sheets.get(SheetHandle::from_raw(sheet).index()) else {
            return found;
        };
        for &(column, next_row) in &cells.waiting {
            // Cells below each other mostly have the same style.
            let mut last_style = None;
            let used = data.cells.used_cells(column, next_row..usize::MAX);
            let styles = used
                .map(|(_, cell)| cell.style)
                .filter(|&style| last_style.replace(style) != Some(style));
            found.extend(styles.map(|style| (u32_from_usize(column), style)));
        }

        found
    }

    /// How many cells of its own the sheet has.
    pub(super) fn stored(&self, sheet: u32) -> usize {
        self.sheets.get(&sheet).map_or(0, |cells| cells.stored)
    }

    /// Fails if the cells were lost.
    pub(super) fn next_row(&self, sheet: u32) -> Result<Option<u32>, Error> {
        if self.state == State::Lost {
            return Err(SheetFault::TooLittleMemory.into());
        }

        Ok(self.sheets.get(&sheet).and_then(SheetCells::next_row))
    }

    /// Gives out the cells of `row`, the next one, into the empty `cells`, and what their formulas
    /// refer to.
    pub(super) fn give_row<'a>(
        &'a mut self,
        store: &'a CellStore,
        (sheet, row): (u32, u32),
        cells: &mut Vec<(u32, TakenCell)>,
    ) -> Result<Option<RowSource<'a>>, Error> {
        let Some(waiting) = self.sheets.get_mut(&sheet) else {
            return Ok(None);
        };
        waiting
            .prepare(store, SheetHandle::from_raw(sheet))
            .map_err(|_full| SheetFault::TooLittleMemory)?;

        Ok(waiting.chunks.front_mut().map(|chunk| {
            chunk.give_row(row, cells);
            RowSource {
                store,
                cells: chunk,
                facts: &self.facts,
            }
        }))
    }

    /// The sheet is written, so nothing of it needs to be kept.
    pub(super) fn finish_sheet(&mut self, sheet: u32) {
        self.sheets.remove(&sheet);
    }
}

impl WorkbookFacts {
    /// The table that has the cell.
    pub(super) fn table_at(&self, sheet: SheetHandle, at: CellKey) -> Option<&str> {
        let mut tables = self.tables.iter();
        let found = tables.find(|table| {
            table.sheet == sheet
                && (table.first.0..=table.last.0).contains(&at.0)
                && (table.first.1..=table.last.1).contains(&at.1)
        });
        found.map(|table| table.name.as_str())
    }

    pub(super) fn is_always_calculated(&self, sheet: u32, at: CellKey) -> bool {
        self.always_calculated.contains(&(sheet, at))
    }
}

impl SheetCells {
    fn of(data: &SheetData) -> Self {
        let columns = 0..data.cells.n_cols();
        Self {
            stored: data.cells.persisted_count(),
            waiting: columns
                .filter_map(|column| Some((column, next_used(data, column, 0)?)))
                .collect(),
            chunks: VecDeque::new(),
        }
    }

    fn next_row(&self) -> Option<u32> {
        let taken = self.chunks.iter().find_map(TakenCells::next_row);
        taken.or_else(|| {
            let waiting = self.waiting.iter().map(|&(_, row)| row).min();
            waiting.map(u32_from_usize)
        })
    }

    /// Makes the first chunk the one with the next row.
    fn prepare(&mut self, store: &CellStore, sheet: SheetHandle) -> Result<(), TryReserveError> {
        while self
            .chunks
            .front()
            .is_some_and(|chunk| chunk.next_row().is_none())
        {
            self.chunks.pop_front();
        }
        if !self.chunks.is_empty() {
            return Ok(());
        }

        let next = self.waiting.iter().map(|&(_, row)| row).min();
        let (Some(first), Some(data)) = (next, store.sheets.get(sheet.index())) else {
            return Ok(());
        };
        let end = first + CHUNK_ROWS;
        let near = self.waiting.iter().filter(|&&(_, row)| row < end);
        let columns: Vec<_> = near.map(|&(column, _)| column).collect();
        let chunk = TakenCells::take(store, sheet, &columns, first..end)?;

        self.waiting.retain_mut(|(column, next_row)| {
            if *next_row >= end {
                return true;
            }
            next_used(data, *column, end).is_some_and(|row| {
                *next_row = row;
                true
            })
        });
        self.chunks.push_back(chunk);
        Ok(())
    }

    fn take_rest(&mut self, store: &CellStore, sheet: SheetHandle) -> Result<(), TryReserveError> {
        let Some(first) = self.waiting.iter().map(|&(_, row)| row).min() else {
            return Ok(());
        };
        let columns: Vec<_> = self.waiting.iter().map(|&(column, _)| column).collect();
        let rest = TakenCells::take(store, sheet, &columns, first..usize::MAX)?;

        self.waiting.clear();
        self.chunks.push_back(rest);
        Ok(())
    }
}

fn next_used(data: &SheetData, column: usize, row: usize) -> Option<usize> {
    let mut used = data.cells.used_cells(column, row..usize::MAX);
    used.next().map(|(row, _)| row)
}

#[cfg(test)]
mod tests;
