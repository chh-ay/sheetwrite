//! Fills a new sheet while its file is read. A [`SheetLoad`] keeps its cells
//! and texts to itself until [`SheetLoad::attach`]: nothing reads or edits a
//! half-filled sheet, and dropping the load leaves no trace.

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
    Staged(Vec<RowBlock>),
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

    pub(crate) fn append(&mut self, block: RowBlock) -> Result<(), LoadRefusal> {
        let start = self.rows;
        let rows = start + block.rows();
        let columns = self.columns.max(block.width());
        let size = rows.saturating_mul(columns);
        if size > self.cells_max {
            return Err(LoadRefusal::TooManyCells {
                rows_that_fit: self.rows_that_fit(&block),
            });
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
fn write_blocks(cells: &mut CellStorage, blocks: Vec<RowBlock>) {
    let mut start = 0;
    for block in blocks {
        write_block(cells, start, &block);
        start += block.rows();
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
