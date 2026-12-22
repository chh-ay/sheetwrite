//! Fills a new sheet from a file, block by block, while the file is read.
//!
//! A [`SheetLoad`] owns its cells and its texts until [`SheetLoad::attach`]
//! gives them to a store. Nothing can read, edit or recalculate a sheet that
//! is half filled, no string collection of the store can renumber its texts,
//! and dropping the load leaves no trace.
//!
//! Rows arrive in order and their number is unknown until the end. The first
//! blocks are kept as they came, since a small sheet is stored densely, which
//! needs its size. A load that grows past the dense limit moves them to
//! pages, and later blocks go there directly.

use crate::cells::{encode_str_id, MAX_DENSE_CELLS};
use crate::cells::{CellStorage, DirtyRowWrite, StyledCell};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::types::{StringStorage, NO_STRING};

use super::CellStore;

/// Consecutive rows of different lengths, one after the other.
#[derive(Debug, Default)]
pub(crate) struct RowBlock {
    cells: Vec<StyledCell>,
    /// Where each row ends in `cells`.
    row_ends: Vec<usize>,
}

impl RowBlock {
    pub(crate) fn push_cell(&mut self, cell: StyledCell) {
        self.cells.push(cell);
    }

    pub(crate) fn end_row(&mut self) {
        self.row_ends.push(self.cells.len());
    }

    pub(crate) fn rows(&self) -> usize {
        self.row_ends.len()
    }

    /// Whether the block is large enough to hand over: about 1 MB of cells,
    /// or as many rows, for a file of empty lines.
    pub(crate) fn is_full(&self) -> bool {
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

/// Why a load can't take more rows or can't become a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoadRefusal {
    /// The store's sheets would pass their cell limit.
    TooManyCells,
    OutOfMemory,
}

enum Cells {
    /// Blocks in row order, until the size of the sheet is known.
    Staged(Vec<RowBlock>),
    Paged(CellStorage),
}

pub(crate) struct SheetLoad {
    cells: Cells,
    strings: StringStorage,
    rows: usize,
    columns: usize,
    /// The most cells of the sheet, rows times columns.
    cells_max: usize,
}

/// The styles a load gave its cells are numbers of its own, from 0 for none;
/// a list gives the store's style of each.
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

    /// The payload of a text cell.
    pub(crate) fn text(&mut self, text: &str) -> u64 {
        encode_str_id(self.strings.intern(text))
    }

    pub(crate) const fn rows(&self) -> usize {
        self.rows
    }

    pub(crate) const fn columns(&self) -> usize {
        self.columns
    }

    /// Adds `block` below the rows so far.
    pub(crate) fn append(&mut self, block: RowBlock) -> Result<(), LoadRefusal> {
        let start = self.rows;
        let rows = start + block.rows();
        let columns = self.columns.max(block.width());
        let size = rows.saturating_mul(columns);
        if size > self.cells_max {
            return Err(LoadRefusal::TooManyCells);
        }
        self.rows = rows;
        self.columns = columns;
        match &mut self.cells {
            Cells::Staged(blocks) => blocks.push(block),
            Cells::Paged(cells) => {
                cells.grow_local(columns, rows);
                write_block(cells, start, &block);
            }
        }
        if size > MAX_DENSE_CELLS {
            self.move_to_pages()?;
        }
        Ok(())
    }

    fn move_to_pages(&mut self) -> Result<(), LoadRefusal> {
        let Cells::Staged(blocks) = &mut self.cells else {
            return Ok(());
        };
        let blocks = std::mem::take(blocks);
        let mut cells = CellStorage::try_new_local(self.columns, self.rows)
            .map_err(|_message| LoadRefusal::OutOfMemory)?;
        write_blocks(&mut cells, blocks);
        self.cells = Cells::Paged(cells);
        Ok(())
    }

    /// Gives the loaded cells to `sheet`, a live sheet of `store` that holds
    /// nothing yet and has the load's size or none.
    pub(crate) fn attach(
        mut self,
        store: &mut CellStore,
        sheet: SheetHandle,
        styles: StyleIds<'_>,
    ) -> Result<(), LoadRefusal> {
        let size = self.rows.saturating_mul(self.columns);
        let is_dense =
            matches!(self.cells, Cells::Staged(_)) && store.dense_cells_fit(Some(sheet), size);
        if !is_dense {
            if !store.local_paged_cells_fit(Some(sheet), size) {
                return Err(LoadRefusal::TooManyCells);
            }
            self.move_to_pages()?;
        }
        let mut cells = match self.cells {
            Cells::Paged(cells) => cells,
            Cells::Staged(blocks) => {
                let mut cells = CellStorage::try_new(self.columns, self.rows)
                    .map_err(|_message| LoadRefusal::OutOfMemory)?;
                write_blocks(&mut cells, blocks);
                cells
            }
        };

        let texts = store.strings.adopt(self.strings);
        if let Some(texts) = texts {
            cells.remap_string_ids(&texts);
        }
        if styles.iter().enumerate().any(|(own, &id)| own as u32 != id) {
            cells.remap_styles(styles);
        }
        store.sheets[sheet] = SheetData::with_cells(cells);
        Ok(())
    }
}

/// Writes consecutive blocks from the first row on, freeing each when it is
/// written.
fn write_blocks(cells: &mut CellStorage, blocks: Vec<RowBlock>) {
    let mut start = 0;
    for block in blocks {
        write_block(cells, start, &block);
        start += block.rows();
    }
}

/// Writes the cells of `block` that hold a value or a style; `cells` holds
/// nothing there, and an empty page takes no memory.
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
                live.push(row as u32);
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
    /// Takes the texts of `loaded` over and returns the id each has here, or
    /// `None` when the ids stay as they are, because this pool was empty.
    fn adopt(&mut self, loaded: Self) -> Option<Vec<u32>> {
        if self.len() == 0 {
            let epoch = self.epoch.wrapping_add(1);
            *self = loaded;
            self.epoch = epoch;
            self.postpone_collection();
            return None;
        }
        let ids = (0..loaded.len() as u32)
            .map(|id| loaded.get(id).map_or(NO_STRING, |text| self.intern(text)))
            .collect();
        Some(ids)
    }
}
