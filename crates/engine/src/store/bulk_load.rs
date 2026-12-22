//! Fills a new sheet while its file is read. A [`SheetLoad`] keeps its cells
//! and texts to itself until [`SheetLoad::attach`]: nothing reads or edits a
//! half-filled sheet, and dropping the load leaves no trace.

mod formulas;

pub(crate) use formulas::LoadedFormula;
pub(crate) use formulas::SavedResult;

use crate::cells::{encode_str_id, MAX_DENSE_CELLS};
use crate::cells::{CellStorage, DirtyRowWrite, StyledCell};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::types::{StringStorage, NO_STRING};

use super::CellStore;

#[derive(Debug, Default)]
pub(crate) struct RowBlock {
    cells: Vec<StyledCell>,
    row_ends: Vec<usize>,
}

impl RowBlock {
    pub(crate) fn push_cell(&mut self, cell: StyledCell) {
        self.cells.push(cell);
    }

    pub(crate) fn end_row(&mut self) {
        self.row_ends.push(self.cells.len());
    }

    pub(crate) const fn rows(&self) -> usize {
        self.row_ends.len()
    }

    /// About 1 MB of cells, or as many rows for a file of empty lines.
    pub(crate) const fn is_full(&self) -> bool {
        const FULL: usize = 1 << 16;
        self.cells.len() >= FULL || self.row_ends.len() >= FULL
    }

    fn width(&self) -> usize {
        self.each_row().map(<[StyledCell]>::len).max().unwrap_or(0)
    }

    fn each_row(&self) -> impl Iterator<Item = &[StyledCell]> {
        let starts = std::iter::once(0).chain(self.row_ends.iter().copied());
        starts
            .zip(&self.row_ends)
            .map(|(start, &end)| self.cells.get(start..end).unwrap_or_default())
    }
}

/// Cells for any place of the sheet, column by column from the top down.
#[derive(Debug)]
pub(crate) struct PlacedCells {
    pub(crate) first_row: usize,
    pub(crate) first_column: usize,
    pub(crate) row_count: usize,
    pub(crate) cells: Vec<StyledCell>,
}

impl PlacedCells {
    fn each_column(&self) -> impl Iterator<Item = &[StyledCell]> {
        self.cells.chunks_exact(self.row_count)
    }

    /// The rows and columns the sheet needs for the cells that aren't empty.
    fn needed_size(&self) -> (usize, usize) {
        let mut size = (0, 0);
        for (offset, column) in self.each_column().enumerate() {
            let last = column.iter().rposition(|cell| *cell != StyledCell::EMPTY);
            if let Some(row) = last {
                size.0 = size.0.max(self.first_row + row + 1);
                size.1 = self.first_column + offset + 1;
            }
        }

        size
    }

    /// Skips empty cells, so an empty page takes no memory.
    fn write(&self, target: &mut CellStorage) {
        let mut live: Vec<u32> = Vec::with_capacity(self.row_count);
        for (offset, column) in self.each_column().enumerate() {
            live.clear();
            let rows = (0..).zip(column);
            live.extend(rows.filter_map(|(row, cell)| (*cell != StyledCell::EMPTY).then_some(row)));
            if live.is_empty() {
                continue;
            }

            target.write_column_cells(
                self.first_column + offset,
                &live,
                |row| {
                    let cell = column[row];
                    (self.first_row + row, cell.kind, cell.payload, cell.style)
                },
                DirtyRowWrite::Update,
            );
        }
    }
}

enum Staged {
    Rows { start: usize, block: RowBlock },
    Placed(PlacedCells),
}

impl Staged {
    fn write(&self, target: &mut CellStorage) {
        match self {
            Self::Rows { start, block } => write_block(target, *start, block),
            Self::Placed(cells) => cells.write(target),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRefusal {
    /// A sheet of only the first `rows_that_fit` rows has few enough cells.
    TooManyCells {
        rows_that_fit: usize,
    },
    OutOfMemory,
}

enum Cells {
    /// A dense sheet needs its size first.
    Staged(Vec<Staged>),
    Paged(CellStorage),
}

pub(crate) struct SheetLoad {
    cells: Cells,
    strings: StringStorage,
    rows: usize,
    columns: usize,
    cells_max: usize,
}

/// The store's style for each style number that the loaded cells carry.
type StyleIds<'a> = &'a [u32];

impl SheetLoad {
    pub(crate) fn new(cells_max: usize) -> Self {
        Self {
            cells: Cells::Staged(Vec::new()),
            strings: StringStorage::new(),
            rows: 0,
            columns: 0,
            cells_max,
        }
    }

    pub(crate) fn text(&mut self, text: &str) -> u64 {
        encode_str_id(self.strings.intern(text))
    }

    pub(crate) const fn rows(&self) -> usize {
        self.rows
    }

    pub(crate) const fn columns(&self) -> usize {
        self.columns
    }

    /// Adds rows below all others.
    pub(crate) fn append(&mut self, block: RowBlock) -> Result<(), LoadRefusal> {
        let start = self.rows;
        let size = (start + block.rows(), block.width());
        self.add(size, Staged::Rows { start, block })
    }

    /// Adds cells where no others are yet.
    pub(crate) fn place(&mut self, cells: PlacedCells) -> Result<(), LoadRefusal> {
        self.add(cells.needed_size(), Staged::Placed(cells))
    }

    fn add(&mut self, needed: (usize, usize), block: Staged) -> Result<(), LoadRefusal> {
        let rows = self.rows.max(needed.0);
        let columns = self.columns.max(needed.1);
        let size = rows.saturating_mul(columns);
        if size > self.cells_max {
            let rows_that_fit = match &block {
                Staged::Rows { block: rows, .. } => self.rows_that_fit(rows),
                Staged::Placed(_) => self.cells_max / columns,
            };
            return Err(LoadRefusal::TooManyCells { rows_that_fit });
        }

        self.rows = rows;
        self.columns = columns;
        match &mut self.cells {
            Cells::Staged(blocks) => blocks.push(block),
            Cells::Paged(cells) => {
                cells.grow_local(columns, rows);
                block.write(cells);
            }
        }

        if size > MAX_DENSE_CELLS {
            self.move_to_pages()?;
        }

        Ok(())
    }

    /// The loaded rows and those of `block` before the first one that is too many or too wide.
    fn rows_that_fit(&self, block: &RowBlock) -> usize {
        let mut columns = self.columns;
        let mut rows = self.rows;
        for row in block.each_row() {
            columns = columns.max(row.len());
            if (rows + 1).saturating_mul(columns) > self.cells_max {
                break;
            }

            rows += 1;
        }

        rows
    }

    fn move_to_pages(&mut self) -> Result<(), LoadRefusal> {
        let Cells::Staged(staged) = &mut self.cells else {
            return Ok(());
        };

        let blocks = std::mem::take(staged);
        let mut cells = CellStorage::try_new_local(self.columns, self.rows)
            .map_err(|_message| LoadRefusal::OutOfMemory)?;
        write_blocks(&mut cells, blocks);
        self.cells = Cells::Paged(cells);
        Ok(())
    }

    /// `sheet` holds nothing yet and is at least as large as the load.
    pub(crate) fn attach(self, store: &mut CellStore, sheet: SheetHandle, styles: StyleIds<'_>) {
        let target = &mut store.sheets[sheet].cells;
        match self.cells {
            Cells::Staged(blocks) => write_blocks(target, blocks),
            Cells::Paged(mut cells) => {
                cells.grow_local(target.n_cols(), target.row_count());
                *target = cells;
            }
        }

        if let Some(texts) = store.strings.adopt(self.strings) {
            target.remap_string_ids(&texts);
        }

        if !styles.iter().copied().eq(0..u32_from_usize(styles.len())) {
            target.remap_styles(styles);
        }
    }
}

/// Frees each block once it is written.
fn write_blocks(cells: &mut CellStorage, blocks: Vec<Staged>) {
    for block in blocks {
        block.write(cells);
    }
}

/// Skips empty cells, so an empty page takes no memory.
fn write_block(cells: &mut CellStorage, start: usize, block: &RowBlock) {
    let mut row_starts = Vec::with_capacity(block.rows());
    let mut cell_start = 0;
    for &end in &block.row_ends {
        row_starts.push(cell_start);
        cell_start = end;
    }

    let mut live: Vec<u32> = Vec::with_capacity(block.rows());
    for column in 0..block.width() {
        live.clear();
        for (row, (&from, &end)) in row_starts.iter().zip(&block.row_ends).enumerate() {
            let at = from + column;
            if at < end && block.cells[at] != StyledCell::EMPTY {
                live.push(u32_from_usize(row));
            }
        }

        if live.is_empty() {
            continue;
        }

        cells.write_column_cells(
            column,
            &live,
            |row| {
                let cell = block.cells[row_starts[row] + column];
                (start + row, cell.kind, cell.payload, cell.style)
            },
            DirtyRowWrite::Update,
        );
    }
}

impl StringStorage {
    /// Returns the new id of each text, or `None` when the ids stay the same.
    fn adopt(&mut self, loaded: Self) -> Option<Vec<u32>> {
        if self.len() == 0 {
            let epoch = self.epoch.wrapping_add(1);
            *self = loaded;
            self.epoch = epoch;
            self.postpone_collection();
            return None;
        }

        let ids = (0..u32_from_usize(loaded.len()))
            .map(|id| loaded.get(id).map_or(NO_STRING, |text| self.intern(text)))
            .collect();
        Some(ids)
    }
}
