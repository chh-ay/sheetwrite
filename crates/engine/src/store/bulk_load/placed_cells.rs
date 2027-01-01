use sheetwrite_document::{BlockCell, BlockSize, CellBlock};

use super::{cell_values, count_set, Block, Calculation, LoadRefusal, SheetLoad, UnreadFormulas};
use crate::cells::{CellStorage, DirtyRowWrite, StyledCell};
use crate::convert::usize_from_u32;
use crate::types::{CellKey, KIND_STRING};

/// What the cell shows until its formula is read. The formula goes to those that wait.
fn shown_value<'a>(
    cell: BlockCell<'a>,
    at: CellKey,
    formulas: &mut UnreadFormulas,
) -> BlockCell<'a> {
    let BlockCell::Formula(formula) = cell else {
        return cell;
    };

    let text = formula.text();
    let without_sign = text.strip_prefix('=').unwrap_or(text);
    formulas.push(at, without_sign, Calculation::WholeRanges);
    let area = formula.array_area().or_else(|| formula.held_spill());
    if area.is_some_and(|size| size != BlockSize::ONE_CELL) {
        formulas.note_filled_cells();
    }
    formula.saved().unwrap_or(BlockCell::Blank)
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
}

impl Block for PlacedCells {
    fn count_set(&self) -> usize {
        count_set(&self.cells)
    }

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

impl SheetLoad<PlacedCells> {
    /// Adds cells where no others are yet.
    pub(crate) fn place(&mut self, cells: PlacedCells) -> Result<(), LoadRefusal> {
        let needed = cells.needed_size();
        let columns = self.columns.max(needed.1).max(1);
        self.add(needed, cells, |load, _| load.cells_max.div_euclid(columns))
    }

    /// Adds a block of a document where no other cells are yet. Its saved results go into the
    /// cells, and its formulas to those that wait.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "opening a document is the first caller")
    )]
    pub(crate) fn place_block(
        &mut self,
        first: CellKey,
        block: &CellBlock,
        formulas: &mut UnreadFormulas,
    ) -> Result<(), LoadRefusal> {
        let size = block.size();
        let row_count = usize_from_u32(size.rows.get());
        let mut cells = vec![StyledCell::EMPTY; row_count * usize_from_u32(size.columns.get())];
        // Column by column from the top down, as both lists of cells.
        let places = (first.1..).flat_map(|column| {
            let rows = (first.0..).take(row_count);
            rows.map(move |row| (row, column))
        });
        let contents = block.content().into_iter().flat_map(|all| all.columns());
        for ((cell, given), at) in cells.iter_mut().zip(contents.flatten()).zip(places) {
            let shown = shown_value(given, at, formulas);
            (cell.kind, cell.payload) = if let BlockCell::Text(text) = shown {
                (KIND_STRING, self.text(text))
            } else {
                cell_values::plain(shown)
            };
        }
        let styles = block.styles().into_iter().flat_map(|all| all.columns());
        for (cell, style) in cells.iter_mut().zip(styles.flatten()) {
            cell.style = *style;
        }

        self.place(PlacedCells {
            first_row: usize_from_u32(first.0),
            first_column: usize_from_u32(first.1),
            row_count,
            cells,
        })
    }
}
