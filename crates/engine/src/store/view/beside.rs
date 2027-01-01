//! The texts beside a part that can run into it, because every cell on the way is blank.

use std::ops::Range;

use sheetwrite_base::{Area, Col, Row};

use super::shown_lines::ShownLines;
use super::{bounds_of, Reader, ViewedPart, ViewedValue};
use crate::cells::{CellStorage, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::types::{KIND_EMPTY, KIND_STRING};

/// A text beside the part. Whoever draws it knows its width, alignment and wrapping, and so
/// whether it reaches the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewedBeside {
    /// The place of its row in the part.
    pub row: u32,
    pub column: Col,
    /// The place of its cell in the cells of the view.
    pub cell: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stop {
    Text,
    Other,
}

/// `None` lets a text pass. A cell that isn't loaded (`None`) can hold anything.
const fn stop_of(cell: Option<StyledCell>) -> Option<Stop> {
    match cell {
        Some(StyledCell {
            kind: KIND_EMPTY, ..
        }) => None,
        Some(StyledCell {
            kind: KIND_STRING, ..
        }) => Some(Stop::Text),
        _ => Some(Stop::Other),
    }
}

/// The rows of a part with a blank cell at its edge and nothing found yet beyond it.
#[derive(Default)]
struct OpenRows {
    rows: Vec<u32>,
    /// For each of them its place in the part, and the columns up to the nearest merge.
    places: Vec<(usize, Range<u32>)>,
    /// From the first to the last, when few others lie between them. A sorted sheet shows
    /// rows that lie far apart.
    together: Option<Range<usize>>,
}

impl OpenRows {
    fn add(&mut self, row: u32, place: usize, reach: Range<u32>) {
        self.rows.push(row);
        self.places.push((place, reach));
    }

    fn look_for_neighbours(&mut self) {
        self.together =
            self.rows
                .iter()
                .min()
                .zip(self.rows.iter().max())
                .and_then(|(&first, &last)| {
                    let together = usize_from_u32(first)..usize_from_u32(last) + 1;
                    (together.len() <= self.rows.len() * 4).then_some(together)
                });
    }

    /// Where the rows stop in this column, each by its place in `rows`.
    fn stops_in(&self, cells: &CellStorage, column: u32) -> Vec<(usize, Stop)> {
        let index = usize_from_u32(column);
        let is_blank = |rows: &Range<usize>| cells.is_seen_blank(index, rows.clone());
        let mut stops = Vec::new();
        if self.together.as_ref().is_some_and(is_blank) {
            return stops;
        }

        let mut visit = |at: usize, cell: Option<StyledCell>| {
            stops.extend(stop_of(cell).map(|stop| (at, stop)));
        };
        if let Some(dense) = cells.dense_column(index) {
            for (at, &row) in self.rows.iter().enumerate() {
                visit(at, Some(dense.cell(usize_from_u32(row))));
            }
        } else {
            cells.visit_paged_rows(&self.rows, index, |at, _, cell| visit(at, cell));
        }
        stops
    }

    /// Returns the places in the part of the rows whose text can pass.
    fn close(&mut self, stops: &[(usize, Stop)], column: u32) -> Vec<usize> {
        let mut found = Vec::new();
        for &(at, stop) in stops.iter().rev() {
            self.rows.remove(at);
            let (place, reach) = self.places.remove(at);
            if stop == Stop::Text && reach.contains(&column) {
                found.push(place);
            }
        }
        self.look_for_neighbours();
        found.reverse();
        found
    }
}

/// A merge at the edge itself leaves nothing.
fn shorten(reach: &mut Range<u32>, edge: u32, merge: Area) {
    let [from, to] = [merge.first(), merge.last()].map(|cell| cell.col.index());
    if to < edge {
        reach.start = reach.start.max(to + 1);
    } else if from > edge {
        reach.end = reach.end.min(from);
    } else {
        *reach = 0..0;
    }
}

impl Reader<'_, '_> {
    /// Only after the cells of the part, whose values it reads.
    pub(super) fn add_texts_beside(&mut self, part: &ViewedPart) {
        let Some(bounds) = bounds_of(&part.rows, &part.columns) else {
            return;
        };
        let used = u32_from_usize(self.store.sheets[self.sheet].cells.n_cols());
        let [first, last] = [bounds.first().col, bounds.last().col];

        if let Some(farthest) = Col::new(0).filter(|&farthest| farthest < first) {
            let open = self.open_rows(part, first, farthest);
            self.add_nearest_texts(part, open, (0..first.index().min(used)).rev());
        }
        if let Some(farthest) = Col::new(used.max(1) - 1).filter(|&farthest| farthest > last) {
            let open = self.open_rows(part, last, farthest);
            self.add_nearest_texts(part, open, last.index() + 1..used);
        }
    }

    fn open_rows(&self, part: &ViewedPart, edge: Col, farthest: Col) -> OpenRows {
        let all_columns =
            edge.index().min(farthest.index())..edge.index().max(farthest.index()) + 1;
        let mut reaches = vec![all_columns; part.rows.len()];
        let looked_at = bounds_of(&part.rows, &[edge, farthest]);
        let shown_rows = ShownLines::of_rows(&part.rows);
        for merge in looked_at.map_or_else(Vec::new, |cells| self.merges_meeting(cells)) {
            let covered = merge.area();
            shown_rows
                .places_in(covered)
                .for_each(|place| shorten(&mut reaches[place], edge.index(), covered));
        }

        let row_count = self.store.sheets[self.sheet].cells.row_count();
        let at_edge = part.columns.iter().position(|&column| column == edge);
        let edge_cells = self.view.cells[at_edge.unwrap_or_default()..]
            .iter()
            .step_by(part.columns.len());
        let mut open = OpenRows::default();
        for ((place, row), (cell, reach)) in
            part.rows.iter().enumerate().zip(edge_cells.zip(reaches))
        {
            let has_cells = usize_from_u32(row.index()) < row_count;
            if has_cells && cell.value == ViewedValue::Blank && !reach.is_empty() {
                open.add(row.index(), place, reach);
            }
        }
        open.look_for_neighbours();
        open
    }

    /// Column by column for all rows, because a column's cells lie together.
    fn add_nearest_texts(
        &mut self,
        part: &ViewedPart,
        mut open: OpenRows,
        outwards: impl Iterator<Item = u32>,
    ) {
        let cells = &self.store.sheets[self.sheet].cells;
        for column in outwards {
            if open.rows.is_empty() {
                return;
            }
            let stops = open.stops_in(cells, column);
            if !stops.is_empty() {
                let places = open.close(&stops, column);
                self.add_found(part, column, &places);
            }
        }
    }

    fn add_found(&mut self, part: &ViewedPart, index: u32, places: &[usize]) {
        let column = Col::new(index).expect("a used column is one of the sheet");
        let first_cell = self.view.cells.len();
        let rows: Vec<Row> = places.iter().map(|&place| part.rows[place]).collect();
        self.add_cells(&rows, &[column]);

        let found = places.iter().zip(first_cell..);
        self.view
            .beside
            .extend(found.map(|(&place, cell)| ViewedBeside {
                row: u32_from_usize(place),
                column,
                cell: u32_from_usize(cell),
            }));
    }
}
