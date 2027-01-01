//! The texts beside a part that can run into it, because every cell on the way is blank.

use std::ops::Range;

use sheetwrite_base::{Area, CellPos, Col, Row};

use super::shown_lines::ShownLines;
use super::{bounds_of, Reader, ViewedPart, ViewedValue};
use crate::cells::StyledCell;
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

/// A row whose cell at the edge of the part is blank, with nothing found yet.
struct OpenRow {
    place: usize,
    /// The columns up to the nearest merge.
    reach: Range<u32>,
}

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

impl Reader<'_, '_> {
    /// Only after the cells of the part, whose values it reads.
    pub(super) fn add_texts_beside(&mut self, part: &ViewedPart) {
        let Some(bounds) = bounds_of(&part.rows, &part.columns) else {
            return;
        };
        let used = u32_from_usize(self.store.sheets[self.sheet].cells.n_cols());
        let [first, last] = [bounds.first().col, bounds.last().col];

        let before = 0..first.index();
        let used_before = 0..first.index().min(used);
        let open = self.open_rows(part, bounds, first, before);
        self.add_nearest_texts(part, open, used_before.rev());

        let after = last.index() + 1..used;
        let open = self.open_rows(part, bounds, last, after.clone());
        self.add_nearest_texts(part, open, after);
    }

    fn open_rows(
        &self,
        part: &ViewedPart,
        bounds: Area,
        edge: Col,
        outside: Range<u32>,
    ) -> Vec<OpenRow> {
        if outside.is_empty() {
            return Vec::new();
        }
        let row_count = self.store.sheets[self.sheet].cells.row_count();
        let at_edge = part.columns.iter().position(|&column| column == edge);
        let at_edge = at_edge.expect("the edge is a column of the part");
        let mut reaches: Vec<Range<u32>> = part
            .rows
            .iter()
            .enumerate()
            .map(|(place, row)| {
                let cell = &self.view.cells[place * part.columns.len() + at_edge];
                let is_open =
                    cell.value == ViewedValue::Blank && usize_from_u32(row.index()) < row_count;
                if is_open {
                    outside.clone()
                } else {
                    0..0
                }
            })
            .collect();

        let farthest = if outside.start > edge.index() {
            outside.end - 1
        } else {
            outside.start
        };
        let farthest = Col::new(farthest).expect("a used column is one of the sheet");
        let looked_at = Area::new(
            CellPos {
                row: bounds.first().row,
                col: edge,
            },
            CellPos {
                row: bounds.last().row,
                col: farthest,
            },
        );
        let shown_rows = ShownLines::of_rows(&part.rows);
        for merge in self.merges_meeting(looked_at) {
            let covered = merge.area();
            let [from, to] = [covered.first(), covered.last()].map(|cell| cell.col.index());
            for place in shown_rows.places_in(covered) {
                let reach = &mut reaches[place];
                if to < edge.index() {
                    reach.start = reach.start.max(to + 1);
                } else if from > edge.index() {
                    reach.end = reach.end.min(from);
                } else {
                    *reach = 0..0;
                }
            }
        }

        reaches
            .into_iter()
            .enumerate()
            .filter(|(_, reach)| !reach.is_empty())
            .map(|(place, reach)| OpenRow { place, reach })
            .collect()
    }

    /// Column by column for all rows, because a column's cells lie together.
    fn add_nearest_texts(
        &mut self,
        part: &ViewedPart,
        mut open: Vec<OpenRow>,
        outwards: impl Iterator<Item = u32>,
    ) {
        let cells = &self.store.sheets[self.sheet].cells;
        let mut rows: Vec<u32> = open
            .iter()
            .map(|one| part.rows[one.place].index())
            .collect();
        let mut stops = Vec::new();

        for column in outwards {
            if open.is_empty() {
                return;
            }

            let mut visit = |at: usize, cell: Option<StyledCell>| {
                let is_in_reach = open[at].reach.contains(&column);
                let stop = if is_in_reach {
                    stop_of(cell)
                } else {
                    Some(Stop::Other)
                };
                stops.extend(stop.map(|stop| (at, stop)));
            };
            let index = usize_from_u32(column);
            if let Some(dense) = cells.dense_column(index) {
                for (at, &row) in rows.iter().enumerate() {
                    visit(at, Some(dense.cell(usize_from_u32(row))));
                }
            } else {
                cells.visit_paged_rows(&rows, index, |at, _, cell| visit(at, cell));
            }

            let mut found = Vec::new();
            for (at, stop) in stops.drain(..).rev() {
                rows.remove(at);
                let closed = open.remove(at);
                if matches!(stop, Stop::Text) {
                    found.push(closed.place);
                }
            }
            found.reverse();
            if !found.is_empty() {
                let column = Col::new(column).expect("a used column is one of the sheet");
                self.add_found(part, column, &found);
            }
        }
    }

    fn add_found(&mut self, part: &ViewedPart, column: Col, places: &[usize]) {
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
