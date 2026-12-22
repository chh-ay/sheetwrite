//! Cells of a load before any sheet has them.

use std::ops::Range;

use sheetwrite_base::Area;

use super::{Cells, PlacedCells, SheetLoad};
use crate::cells::{SourceCell, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{CellKey, KIND_EMPTY};

fn overlap(lines: Range<usize>, start: usize, count: usize) -> Range<usize> {
    lines.start.max(start)..lines.end.min(start + count)
}

fn rows_and_columns(area: Area) -> (Range<usize>, Range<usize>) {
    let (first, last) = (area.first(), area.last());
    let lines = |from: u32, to: u32| usize_from_u32(from)..usize_from_u32(to) + 1;
    (
        lines(first.row.index(), last.row.index()),
        lines(first.col.index(), last.col.index()),
    )
}

impl PlacedCells {
    /// The place of each cell of `area` in `cells`, with its row and column on the sheet.
    fn places(&self, area: Area) -> impl Iterator<Item = (usize, (usize, usize))> {
        let (rows, columns) = rows_and_columns(area);
        let column_count = self.cells.len().div_euclid(self.row_count.max(1));
        let rows = overlap(rows, self.first_row, self.row_count);
        let (first_row, first_column, height) = (self.first_row, self.first_column, self.row_count);

        overlap(columns, self.first_column, column_count).flat_map(move |column| {
            let start = (column - first_column) * height;
            rows.clone()
                .map(move |row| (start + row - first_row, (row, column)))
        })
    }
}

impl SheetLoad<PlacedCells> {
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
                let (rows, columns) = rows_and_columns(area);
                let rows = overlap(rows, 0, self.rows);
                let places = overlap(columns, 0, self.columns)
                    .flat_map(|column| rows.clone().map(move |row| (row, column)));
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

    /// Leaves the cells of `area` without value and format.
    pub(crate) fn clear(&mut self, area: Area) {
        match &mut self.cells {
            Cells::Staged(blocks) => {
                for block in blocks {
                    for (place, _) in block.places(area) {
                        block.cells[place] = StyledCell::EMPTY;
                    }
                }
            }
            Cells::Paged(cells) => {
                let (rows, columns) = rows_and_columns(area);
                for column in overlap(columns, 0, self.columns) {
                    for row in overlap(rows.clone(), 0, self.rows) {
                        cells.write_cell(row, column, SourceCell::new(KIND_EMPTY, 0, 0), None);
                    }
                }
            }
        }
    }
}
