//! Compares two versions of a workbook, sheet by sheet. The log between them says how
//! rows and columns moved and who wrote where, so cells are compared with the cells they
//! were, and not with those at the same address.
//!
//! An answer covers exactly the cells that were asked for. What can't be compared is a
//! [`CompareFault`] or a [`LogMismatch`], never "no change".

mod compare;
mod line_origins;
mod log_mismatch;
mod moved_lines;
mod sheet_log;
#[cfg(test)]
mod test_blocks;
mod writers;

pub use compare::{CompareFault, Difference, Presence, Window};
pub use line_origins::{LineChange, LineChangeKind};
pub use log_mismatch::LogMismatch;
pub use sheet_log::{LogStart, SheetLog, SheetSize};
pub use writers::Writer;

use compare::{added, difference, removed};
use line_origins::{LineOrigin, LineOrigins, RemovedLines};
use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;
use sheetwrite_document::edit::KeptLines;
use writers::Writes;

/// A sheet of the later version, with all that the log says about it.
#[derive(Debug)]
pub struct Sheet {
    rows: LineOrigins,
    columns: LineOrigins,
    writes: Writes,
    is_added: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub cell: CellPos,
    /// Where the cell was; `None` on a new row or column.
    pub earlier: Option<CellPos>,
    pub difference: Difference,
    pub last_writer: Option<Writer>,
}

/// A filled or formatted cell on a row or column that the later version lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemovedCell {
    pub earlier: CellPos,
    pub difference: Difference,
    pub remover: Option<Writer>,
}

/// Which part of an area's changes to list.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    /// The cell to start with, counted row by row.
    pub from: u32,
    pub count_max: usize,
}

/// Row by row.
#[derive(Debug, PartialEq, Eq)]
pub struct Changes<T> {
    pub list: Vec<T>,
    /// The cell to go on with, counted row by row. All cells are done when it is their
    /// count.
    pub next: u32,
}

impl Sheet {
    /// From the first line to the last, without gaps.
    #[must_use]
    pub fn kept_lines(&self, axis: Axis) -> Vec<KeptLines> {
        self.lines(axis).kept_lines()
    }

    /// Empty for a sheet that the earlier version lacks, where every line is new.
    #[must_use]
    pub fn line_changes(&self) -> Vec<LineChange> {
        if self.is_added {
            return Vec::new();
        }

        let mut changes = self.rows.changes();
        changes.extend(self.columns.changes());
        changes
    }

    /// Everyone who wrote the cell, in the order of their first write.
    #[must_use]
    pub fn writers_of(&self, cell: CellPos) -> Vec<Writer> {
        self.writes.writers_of(cell)
    }

    /// Compares the cells of `area` in the later version with the cells they were. `earlier`
    /// may be left out when all cells are on new rows or columns.
    pub fn compare(
        &self,
        area: Area,
        later: &Window<'_>,
        earlier: Option<&Window<'_>>,
        part: Part,
    ) -> Result<Changes<Change>, CompareFault> {
        let outside = CompareFault::OutsideSheet(area.last());
        let column_origins = area
            .columns()
            .map(|column| match self.columns.origin_of(column.index())? {
                LineOrigin::Earlier(earlier_column) => Col::new(earlier_column).map(Some),
                LineOrigin::New => Some(None),
            })
            .collect::<Option<Vec<Option<Col>>>>()
            .ok_or(outside)?;
        let origin_of_row = |row: Row| match self.rows.origin_of(row.index()).ok_or(outside)? {
            LineOrigin::Earlier(earlier_row) => Row::new(earlier_row).map(Some).ok_or(outside),
            LineOrigin::New => Ok(None),
        };

        // An origin is `None` for a new row or column.
        let find = |row_origin: Option<Row>, place: usize, cell| {
            let after = later.cell(cell)?;
            let origin = row_origin.zip(column_origins[place]).map(|corner| CellPos {
                row: corner.0,
                col: corner.1,
            });
            let found = if let Some(origin_cell) = origin {
                let window = earlier.ok_or(CompareFault::OutsideWindow(origin_cell))?;
                difference(window.cell(origin_cell)?, after)
            } else {
                added(after)
            };

            Ok((!found.is_none()).then_some(Change {
                cell,
                earlier: origin,
                difference: found,
                last_writer: None,
            }))
        };
        let mut changes = scan(area, part, origin_of_row, find)?;

        let cells: Vec<CellPos> = changes.list.iter().map(|change| change.cell).collect();
        for (change, writer) in changes
            .list
            .iter_mut()
            .zip(self.writes.last_writers(&cells))
        {
            change.last_writer = writer;
        }

        Ok(changes)
    }

    /// The cells of `area` in the earlier version whose row or column is gone.
    pub fn removed_cells(
        &self,
        area: Area,
        earlier: &Window<'_>,
        part: Part,
    ) -> Result<Changes<RemovedCell>, CompareFault> {
        let column_removals: Vec<Option<RemovedLines>> = area
            .columns()
            .map(|column| self.columns.removal_of(column.index()))
            .collect();
        let removal_of_row = |row: Row| Ok(self.rows.removal_of(row.index()));

        scan(area, part, removal_of_row, |row_removal, place, cell| {
            let Some(lines) = row_removal.or(column_removals[place]) else {
                return Ok(None);
            };

            let found = removed(earlier.cell(cell)?);
            Ok((!found.is_none()).then_some(RemovedCell {
                earlier: cell,
                difference: found,
                remover: lines.author,
            }))
        })
    }

    const fn lines(&self, axis: Axis) -> &LineOrigins {
        match axis {
            Axis::Row => &self.rows,
            Axis::Column => &self.columns,
        }
    }
}

/// Asks `find` for each cell of `area` until the part is full. `find` gets what `of_row` says
/// about the row, and the column's place in the area.
fn scan<R: Copy, T>(
    area: Area,
    part: Part,
    of_row: impl Fn(Row) -> Result<R, CompareFault>,
    find: impl Fn(R, usize, CellPos) -> Result<Option<T>, CompareFault>,
) -> Result<Changes<T>, CompareFault> {
    let width = usize_from_u32(area.lines(Axis::Column).count());
    let start = usize_from_u32(part.from);
    let mut skipped = start % width;
    let mut list = Vec::new();
    let mut next = start;

    for row in area.rows().skip(start / width) {
        let about_row = of_row(row)?;
        for (place, column) in area.columns().enumerate().skip(skipped) {
            if list.len() == part.count_max {
                return Ok(Changes {
                    list,
                    next: u32_from_usize(next),
                });
            }

            list.extend(find(about_row, place, CellPos { row, col: column })?);
            next += 1;
        }
        skipped = 0;
    }

    Ok(Changes {
        list,
        next: u32_from_usize(next),
    })
}

#[cfg(test)]
mod tests;
