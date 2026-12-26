//! Compares two versions of a workbook, sheet by sheet. The log between them says how
//! rows and columns moved and who wrote where, so cells are compared with the cells they
//! were, and not with those at the same address.

mod compare;
mod line_origins;
#[cfg(test)]
mod test_blocks;
mod writers;

pub use compare::Difference;
pub use compare::Presence;
pub use compare::Window;
pub use line_origins::KeptLines;
pub use writers::Writer;

use compare::difference;
use line_origins::LineOrigins;
use sheetwrite_base::{Area, Axis, CellPos, Col, LineShift, Row};
use sheetwrite_document::cells::{BlockSize, CellOffset};
use writers::Writes;

/// A sheet of the later version, as the log between the versions tells it.
#[derive(Debug)]
pub struct Sheet {
    rows: LineOrigins,
    columns: LineOrigins,
    writes: Writes,
}

/// Cells of the later version to compare.
#[derive(Clone, Copy, Debug)]
pub struct Piece<'a> {
    pub area: Area,
    pub window: Window<'a>,
    /// Where the area starts in the window.
    pub first: CellOffset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub cell: CellPos,
    pub difference: Difference,
    pub last_writer: Option<Writer>,
}

#[derive(Debug)]
pub struct Changes {
    /// Row by row.
    pub list: Vec<Change>,
    /// The cell to go on with, counted row by row. All cells are done when it is their
    /// count.
    pub next: u32,
}

impl Sheet {
    /// A sheet that the earlier version had, before anything in the log.
    #[must_use]
    pub fn of_both(row_count: u32, column_count: u32) -> Self {
        Self {
            rows: LineOrigins::unchanged(row_count),
            columns: LineOrigins::unchanged(column_count),
            writes: Writes::default(),
        }
    }

    #[must_use]
    pub fn added(row_count: u32, column_count: u32) -> Self {
        Self {
            rows: LineOrigins::all_new(row_count),
            columns: LineOrigins::all_new(column_count),
            writes: Writes::default(),
        }
    }

    /// Without effect when the shift does not fit the sheet, as the edit had none.
    pub fn shift(&mut self, shift: LineShift) {
        let lines = match shift.axis() {
            Axis::Row => &mut self.rows,
            Axis::Column => &mut self.columns,
        };

        if lines.apply(shift) {
            self.writes.apply(shift);
        }
    }

    pub fn note_write(&mut self, area: Area, writer: Writer) {
        self.writes.add(area, writer);
    }

    /// From the first line to the last, without gaps.
    #[must_use]
    pub fn kept_lines(&self, axis: Axis) -> &[KeptLines] {
        match axis {
            Axis::Row => self.rows.runs(),
            Axis::Column => self.columns.runs(),
        }
    }

    /// Everyone who wrote the cell, in the order of their first write.
    #[must_use]
    pub fn writers_of(&self, cell: CellPos) -> Vec<Writer> {
        self.writes.writers_of(cell)
    }

    /// Compares the cells of `piece` from the cell `from` on, and stops after `count_max`
    /// changes. `earlier` starts with the cell that the first one was; it is `None` for
    /// cells that the earlier version did not have. `None` when a window does not hold
    /// all the cells.
    #[must_use]
    pub fn compare(
        &self,
        piece: &Piece<'_>,
        earlier: Option<&Window<'_>>,
        from: u32,
        count_max: usize,
    ) -> Option<Changes> {
        let (rows, columns) = (piece.area.lines(Axis::Row), piece.area.lines(Axis::Column));
        let size = BlockSize::new(rows.count(), columns.count())?;
        let cell_count = size.cell_count()?;
        let start = CellOffset { row: 0, column: 0 };
        let is_held = piece.window.holds(piece.first, size)
            && earlier.is_none_or(|window| window.holds(start, size));
        if !is_held {
            return None;
        }

        let mut cells = Vec::new();
        let mut differences = Vec::new();
        let mut next = from;
        while next < cell_count && cells.len() < count_max {
            let (row, column) = (
                u32::div_euclid(next, size.columns.get()),
                next % size.columns,
            );
            next += 1;

            let later = piece.window.cell(CellOffset {
                row: piece.first.row + row,
                column: piece.first.column + column,
            })?;
            let before = earlier.and_then(|window| window.cell(CellOffset { row, column }));
            let found = difference(before, later);
            if found.is_none() {
                continue;
            }

            cells.push(CellPos {
                row: Row::new(rows.first() + row)?,
                col: Col::new(columns.first() + column)?,
            });
            differences.push(found);
        }

        let writers = self.writes.last_writers(&cells);
        let list = cells.into_iter().zip(differences).zip(writers);

        Some(Changes {
            list: list
                .map(|((cell, difference), last_writer)| Change {
                    cell,
                    difference,
                    last_writer,
                })
                .collect(),
            next,
        })
    }
}

#[cfg(test)]
mod tests;
