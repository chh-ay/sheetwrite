//! Cells of a load before any sheet has them.

use std::ops::Range;

use sheetwrite_base::Area;

use super::{Cells, PlacedCells, SheetLoad};
use crate::cells::{SourceCell, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{CellKey, KIND_EMPTY};

/// Row and column.
type Place = (usize, usize);

fn overlap(lines: Range<usize>, start: usize, count: usize) -> Range<usize> {
    lines.start.max(start)..lines.end.min(start + count)
}

fn rows_and_columns(area: Area) -> [Range<usize>; 2] {
    let (first, last) = (area.first(), area.last());
    let lines = |from: u32, to: u32| usize_from_u32(from)..usize_from_u32(to) + 1;
    [
        lines(first.row.index(), last.row.index()),
        lines(first.col.index(), last.col.index()),
    ]
}

impl PlacedCells {
    /// The place of each cell of `area` in `cells`, with its row and column on the sheet.
    fn places(&self, area: Area) -> impl Iterator<Item = (usize, Place)> {
        let [rows, columns] = rows_and_columns(area);
        let column_count = self.cells.len().div_euclid(self.row_count.max(1));
        let own_rows = overlap(rows, self.first_row, self.row_count);
        let own_columns = overlap(columns, self.first_column, column_count);
        let (first_row, first_column, height) = (self.first_row, self.first_column, self.row_count);

        each_place(own_rows, own_columns).map(move |(row, column)| {
            let place = (column - first_column) * height + row - first_row;
            (place, (row, column))
        })
    }

    /// Empties the cells of `area`, and returns how many weren't empty.
    fn clear(&mut self, area: Area) -> usize {
        let mut cleared = 0;
        for (place, _) in self.places(area) {
            let cell = std::mem::replace(&mut self.cells[place], StyledCell::EMPTY);
            cleared += usize::from(cell != StyledCell::EMPTY);
        }

        cleared
    }
}

fn each_place(rows: Range<usize>, columns: Range<usize>) -> impl Iterator<Item = (usize, usize)> {
    columns.flat_map(move |column| rows.clone().map(move |row| (row, column)))
}

impl SheetLoad<PlacedCells> {
    /// The cells of `area` within the load.
    fn places(&self, area: Area) -> impl Iterator<Item = Place> + use<> {
        let [rows, columns] = rows_and_columns(area);
        each_place(
            overlap(rows, 0, self.rows),
            overlap(columns, 0, self.columns),
        )
    }

    /// Takes the cells of `area` out of the load, with their formats.
    pub(crate) fn clear(&mut self, area: Area) {
        let places = self.places(area);
        self.set_cells -= match &mut self.cells {
            Cells::Staged(blocks) => blocks.iter_mut().map(|block| block.clear(area)).sum(),
            Cells::Paged(cells) => {
                let mut cleared: usize = 0;
                for (row, column) in places {
                    let index = cells.index(row, column);
                    let is_set =
                        cells.source_kind_at(index) != KIND_EMPTY || cells.style_at(index) != 0;
                    if is_set {
                        cells.write_cell(row, column, SourceCell::new(KIND_EMPTY, 0, 0), None);
                        cleared += 1;
                    }
                }
                cleared
            }
        };
    }

    /// The cells of `area` with a value. Formulas aren't among them.
    pub(crate) fn values_in(&self, area: Area) -> Vec<(CellKey, StyledCell)> {
        let key = |(row, column)| (u32_from_usize(row), u32_from_usize(column));
        match &self.cells {
            Cells::Staged(blocks) => {
                let cells = blocks.iter().flat_map(|block| {
                    let places = block.places(area);
                    places.map(|(place, at)| (key(at), block.cells[place]))
                });
                cells.filter(|(_, cell)| cell.kind != KIND_EMPTY).collect()
            }
            Cells::Paged(cells) => {
                let places = self.places(area);
                let found = places.filter_map(|(row, column)| {
                    let index = cells.index(row, column);
                    let (kind, payload) = cells.source_at(index);
                    let style = cells.style_at(index);
                    let cell = StyledCell {
                        kind,
                        payload,
                        style,
                    };

                    (kind != KIND_EMPTY).then(|| (key((row, column)), cell))
                });
                found.collect()
            }
        }
    }
}
