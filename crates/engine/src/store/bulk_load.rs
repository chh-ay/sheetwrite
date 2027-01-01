//! A [`SheetLoad`] keeps its cells and texts to itself until [`SheetLoad::attach`]: nothing reads
//! or edits a half-filled sheet, and dropping the load leaves no trace.

mod areas;
mod called_functions;
pub(crate) mod cell_values;
pub(crate) mod hidden_rows;
mod placed_cells;
pub(crate) mod sheet_size;
mod unread_formulas;
mod waiting;

pub(crate) use called_functions::called_functions;
pub(crate) use placed_cells::PlacedCells;
pub(crate) use unread_formulas::{Calculation, Source, UnreadFormula, UnreadFormulas};
pub(crate) use waiting::{FirstOfGroup, ReadCell, WaitingFormulas, WaitingSheet};

use crate::cells::{encode_str_id, CellStorage, DirtyRowWrite, StyledCell, MAX_DENSE_CELLS};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::types::StringStorage;

use super::CellStore;

#[derive(Debug, Default)]
pub(crate) struct RowBlock {
    first_row: usize,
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
            .map(|(start, &end)| &self.cells[start..end])
    }
}

pub(crate) trait Block {
    fn count_set(&self) -> usize;

    /// Skips empty cells, so an empty page takes no memory.
    fn write(&self, target: &mut CellStorage);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRefusal {
    /// A sheet of only the first `rows_that_fit` rows has few enough cells.
    TooManyCells {
        rows_that_fit: usize,
    },
    OutOfMemory,
    /// The sheet doesn't hold as many cells as the file has: a fault of this program.
    LostCells {
        read: usize,
        stored: usize,
    },
}

enum Cells<B> {
    /// A dense sheet needs its size first.
    Staged(Vec<B>),
    Paged(CellStorage),
}

/// All blocks of a load are of one kind `B`.
pub(crate) struct SheetLoad<B> {
    cells: Cells<B>,
    strings: StringStorage,
    rows: usize,
    columns: usize,
    cells_max: usize,
    set_cells: usize,
}

/// The store's styles by the style number that the loaded cells carry.
type StyleIds<'a> = &'a [u32];

impl<B: Block> SheetLoad<B> {
    pub(crate) fn new(cells_max: usize) -> Self {
        Self {
            cells: Cells::Staged(Vec::new()),
            strings: StringStorage::new(),
            rows: 0,
            columns: 0,
            cells_max,
            set_cells: 0,
        }
    }

    pub(crate) fn text(&mut self, text: &str) -> u64 {
        encode_str_id(self.strings.intern(text))
    }

    /// `id` is of a text cell of this load.
    pub(crate) fn text_of(&self, id: u32) -> &str {
        self.strings
            .get(id)
            .expect("`text` gave the id, and a load drops no text")
    }

    pub(crate) const fn rows(&self) -> usize {
        self.rows
    }

    pub(crate) const fn columns(&self) -> usize {
        self.columns
    }

    fn add(
        &mut self,
        needed: (usize, usize),
        block: B,
        rows_that_fit: impl FnOnce(&Self, &B) -> usize,
    ) -> Result<(), LoadRefusal> {
        let rows = self.rows.max(needed.0);
        let columns = self.columns.max(needed.1);
        let size = rows.saturating_mul(columns);
        if size > self.cells_max {
            return Err(LoadRefusal::TooManyCells {
                rows_that_fit: rows_that_fit(self, &block),
            });
        }

        self.rows = rows;
        self.columns = columns;
        self.set_cells += block.count_set();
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

    fn move_to_pages(&mut self) -> Result<(), LoadRefusal> {
        let Cells::Staged(staged) = &mut self.cells else {
            return Ok(());
        };

        let blocks = std::mem::take(staged);
        let mut cells = CellStorage::try_new_local(self.columns, self.rows)
            .map_err(|_| LoadRefusal::OutOfMemory)?;
        write_blocks(&mut cells, blocks);
        self.cells = Cells::Paged(cells);
        Ok(())
    }

    /// `sheet` holds nothing yet and is at least as large as the load.
    pub(crate) fn attach(
        mut self,
        store: &mut CellStore,
        sheet: SheetHandle,
        styles: StyleIds<'_>,
    ) -> Result<(), LoadRefusal> {
        let target = &mut store.sheets[sheet].cells;
        // A sheet with a datasource drops pages that it can load again. It can't load these.
        if target.is_datasource_paged() {
            self.move_to_pages()?;
        }

        match self.cells {
            Cells::Staged(blocks) => write_blocks(target, blocks),
            Cells::Paged(mut cells) => {
                cells.grow_local(target.n_cols(), target.row_count());
                *target = cells;
            }
        }

        let (read, stored) = (self.set_cells, target.count_set());
        if read != stored {
            return Err(LoadRefusal::LostCells { read, stored });
        }

        if let Some(texts) = store.strings.adopt(self.strings) {
            target.remap_string_ids(&texts);
        }

        if !styles.iter().copied().eq(0..u32_from_usize(styles.len())) {
            target.remap_styles(styles);
        }

        Ok(())
    }
}

fn count_set(cells: &[StyledCell]) -> usize {
    let set = cells.iter().filter(|cell| **cell != StyledCell::EMPTY);
    set.count()
}

impl SheetLoad<RowBlock> {
    pub(crate) fn append(&mut self, mut block: RowBlock) -> Result<(), LoadRefusal> {
        block.first_row = self.rows;
        let size = (self.rows + block.rows(), block.width());
        self.add(size, block, Self::rows_that_fit)
    }

    /// Counts the rows before the first one that is too many or too wide.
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
}

/// Frees each block once it is written.
fn write_blocks(cells: &mut CellStorage, blocks: Vec<impl Block>) {
    for block in blocks {
        block.write(cells);
    }
}

impl Block for RowBlock {
    fn count_set(&self) -> usize {
        count_set(&self.cells)
    }

    fn write(&self, target: &mut CellStorage) {
        let mut row_starts = Vec::with_capacity(self.rows());
        let mut cell_start = 0;
        for &end in &self.row_ends {
            row_starts.push(cell_start);
            cell_start = end;
        }

        let mut live: Vec<u32> = Vec::with_capacity(self.rows());
        for column in 0..self.width() {
            live.clear();
            let rows = (0..).zip(row_starts.iter().zip(&self.row_ends));
            live.extend(rows.filter_map(|(row, (&from, &end))| {
                let at = from + column;
                let is_live = at < end && self.cells[at] != StyledCell::EMPTY;
                is_live.then_some(row)
            }));
            if live.is_empty() {
                continue;
            }

            target.write_column_cells(
                column,
                &live,
                |row| {
                    let cell = self.cells[row_starts[row] + column];
                    (self.first_row + row, cell.kind, cell.payload, cell.style)
                },
                DirtyRowWrite::Update,
            );
        }
    }
}

impl StringStorage {
    /// Returns the new ids by old id, or `None` when the ids stay the same.
    fn adopt(&mut self, loaded: Self) -> Option<Vec<u32>> {
        if self.len() == 0 {
            let epoch = self.epoch.wrapping_add(1);
            *self = loaded;
            self.epoch = epoch;
            self.postpone_collection();
            return None;
        }

        let ids = (0..u32_from_usize(loaded.len()))
            .map(|id| self.intern(loaded.get(id).expect("ids count up from 0")))
            .collect();
        Some(ids)
    }
}
