use super::{count_set, Block, LoadRefusal, SheetLoad};
use crate::cells::{CellStorage, DirtyRowWrite, StyledCell};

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
}
