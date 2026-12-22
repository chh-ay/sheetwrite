//! Whether the unsaved cells of a transaction fit, before any of them is written.
//! Sheets with a data source keep a limited number of them.
//!
//! A bridge: it goes once one engine call makes a whole transaction, because that
//! call sees the changes themselves.

use rustc_hash::FxHashSet;
use sheetwrite_base::{Axis, LineMove, LineShift, Lines};

use super::CellStore;
use crate::cells::CellStorage;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;

/// The steps arrive as numbers: a kind, a sheet and what the kind needs.
const CELLS: u32 = 0;
const AREA: u32 = 1;
const INSERT_LINES: u32 = 2;
const REMOVE_LINES: u32 = 3;
const MOVE_LINES: u32 = 4;
const NEW_SHEET: u32 = 5;

type Place = (u32, u32);

/// What a transaction writes to the sheets, one step after the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlannedStep<'s> {
    /// The row and the column of each cell. None is written unless `last`, the last
    /// cell of their range, is on the sheet.
    Cells {
        last: Place,
        cells: &'s [[u32; 2]],
    },
    Area {
        first: Place,
        size: Place,
    },
    /// `None` for lines that no sheet has.
    Shift(Option<LineShift>),
    /// The number stands for the sheet until it gets a handle.
    NewSheet {
        size: Place,
    },
}

/// The answer for the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlannedRoom {
    Fits,
    /// At least this many cells of one sheet would be unsaved.
    TooMany {
        unsaved_count: usize,
    },
    /// The step moves lines that the sheet doesn't have.
    OutsideSheet {
        step: usize,
    },
    /// The numbers don't form steps.
    Unreadable,
}

/// The unsaved cells of a sheet as the steps so far leave them.
struct PlannedSheet {
    row_count: u32,
    column_count: u32,
    /// `None` for a sheet that the transaction adds.
    held_by: Option<SheetHandle>,
    unsaved_count: usize,
    /// At their places after the steps so far. Before the first shift only those that
    /// the transaction adds, since the store knows the others.
    unsaved: FxHashSet<Place>,
    has_moved: bool,
}

impl CellStore {
    /// Plans the steps without changing anything. `count_max` is the limit of each
    /// sheet.
    #[must_use]
    pub fn planned_room(&self, steps: &[u32], count_max: usize) -> PlannedRoom {
        // A transaction writes to few sheets.
        let mut sheets: Vec<(u32, PlannedSheet)> = Vec::new();
        let mut rest = steps;
        let mut step = 0;

        while !rest.is_empty() {
            let Some((sheet, planned)) = read_step(&mut rest) else {
                return PlannedRoom::Unreadable;
            };
            let known = sheets.iter().position(|(number, _)| *number == sheet);
            let place = known.unwrap_or_else(|| {
                let state = match planned {
                    PlannedStep::NewSheet { size } => PlannedSheet::added(size),
                    PlannedStep::Cells { .. }
                    | PlannedStep::Area { .. }
                    | PlannedStep::Shift(_) => self.planned_sheet(SheetHandle::from_raw(sheet)),
                };
                sheets.push((sheet, state));
                sheets.len() - 1
            });
            let (_, state) = &mut sheets[place];
            match state.plan(self, planned, count_max) {
                PlannedRoom::Fits => step += 1,
                PlannedRoom::OutsideSheet { .. } => return PlannedRoom::OutsideSheet { step },
                refused @ (PlannedRoom::TooMany { .. } | PlannedRoom::Unreadable) => {
                    return refused;
                }
            }
        }

        PlannedRoom::Fits
    }

    fn planned_sheet(&self, sheet: SheetHandle) -> PlannedSheet {
        let cells = self.sheets.get(sheet.index()).map(|data| &data.cells);
        let count = |lines: usize| u32::try_from(lines).unwrap_or(u32::MAX);
        let unsaved_count = cells
            .and_then(CellStorage::paged_stats)
            .map_or(0, |stats| stats.dirty_cells);

        PlannedSheet {
            row_count: cells.map_or(0, |own| count(own.row_count())),
            column_count: cells.map_or(0, |own| count(own.n_cols())),
            held_by: cells.map(|_| sheet),
            unsaved_count,
            unsaved: FxHashSet::default(),
            has_moved: false,
        }
    }
}

impl PlannedSheet {
    fn added((row_count, column_count): Place) -> Self {
        Self {
            row_count,
            column_count,
            held_by: None,
            unsaved_count: 0,
            unsaved: FxHashSet::default(),
            has_moved: false,
        }
    }

    fn plan(&mut self, store: &CellStore, step: PlannedStep<'_>, count_max: usize) -> PlannedRoom {
        match step {
            PlannedStep::NewSheet { .. } => PlannedRoom::Fits,
            PlannedStep::Cells { last, .. }
                if last.0 >= self.row_count || last.1 >= self.column_count =>
            {
                PlannedRoom::Fits
            }
            PlannedStep::Cells { cells, .. } => {
                let mut places = cells.iter().map(|&cell| cell.into());
                self.write(store, &mut places, count_max)
            }
            PlannedStep::Area { first, size } => self.write_area(store, first, size, count_max),
            PlannedStep::Shift(Some(shift)) => match self.shift(store, shift) {
                PlannedRoom::Fits => self.rewrite_moved_lines(store, shift, count_max),
                refused @ (PlannedRoom::TooMany { .. }
                | PlannedRoom::OutsideSheet { .. }
                | PlannedRoom::Unreadable) => refused,
            },
            PlannedStep::Shift(None) => PlannedRoom::OutsideSheet { step: 0 },
        }
    }

    fn write_area(
        &mut self,
        store: &CellStore,
        first: Place,
        size: Place,
        count_max: usize,
    ) -> PlannedRoom {
        let (rows_left, columns_left) = (
            self.row_count.saturating_sub(first.0),
            self.column_count.saturating_sub(first.1),
        );
        if size.0 > rows_left || size.1 > columns_left {
            // It isn't written. A single cell is skipped, as in `Cells`, and a larger
            // area is refused by its size before anything lists it.
            let cell_count = usize_from_u32(size.0).saturating_mul(usize_from_u32(size.1));
            let unsaved_count = self.unsaved_count.saturating_add(cell_count);
            return if cell_count > 1 && unsaved_count > count_max {
                PlannedRoom::TooMany { unsaved_count }
            } else {
                PlannedRoom::Fits
            };
        }

        let rows = first.0..first.0 + size.0;
        let mut places = (first.1..first.1 + size.1)
            .flat_map(|column| rows.clone().map(move |row| (row, column)));
        self.write(store, &mut places, count_max)
    }

    fn write(
        &mut self,
        store: &CellStore,
        places: &mut dyn Iterator<Item = Place>,
        count_max: usize,
    ) -> PlannedRoom {
        let held = self.held_by.filter(|_| !self.has_moved);
        let cells = held.and_then(|sheet| store.sheets.get(sheet.index()));

        for (row, column) in places {
            let is_unsaved = cells.is_some_and(|data| {
                let (at, of) = (usize_from_u32(row), usize_from_u32(column));
                data.cells.is_cell_dirty(at, of)
            });
            if is_unsaved || !self.unsaved.insert((row, column)) {
                continue;
            }

            self.unsaved_count += 1;
            if self.unsaved_count > count_max {
                return PlannedRoom::TooMany {
                    unsaved_count: self.unsaved_count,
                };
            }
        }

        PlannedRoom::Fits
    }

    fn shift(&mut self, store: &CellStore, shift: LineShift) -> PlannedRoom {
        let length = match shift.axis() {
            Axis::Row => &mut self.row_count,
            Axis::Column => &mut self.column_count,
        };
        let shifted = match shift {
            LineShift::Insert(lines) if lines.first() <= *length => {
                length.checked_add(lines.count())
            }
            LineShift::Remove(lines) if lines.last() < *length => length.checked_sub(lines.count()),
            LineShift::Move(moved)
                if moved.from().last() < *length && moved.landing().last() < *length =>
            {
                Some(*length)
            }
            LineShift::Insert(_) | LineShift::Remove(_) | LineShift::Move(_) => None,
        };
        let Some(new_length) = shifted else {
            return PlannedRoom::OutsideSheet { step: 0 };
        };
        *length = new_length;

        if !std::mem::replace(&mut self.has_moved, true) {
            let held = self
                .held_by
                .and_then(|sheet| store.sheets.get(sheet.index()));
            let unsaved = held.map(|data| data.cells.unsaved_places());
            self.unsaved.extend(unsaved.into_iter().flatten());
        }
        self.unsaved = self
            .unsaved
            .iter()
            .filter_map(|&(row, column)| {
                Some(match shift.axis() {
                    Axis::Row => (shift.carry_line(row)?, column),
                    Axis::Column => (row, shift.carry_line(column)?),
                })
            })
            .collect();
        self.unsaved_count = self.unsaved.len();

        PlannedRoom::Fits
    }

    /// Inserted and removed lines only renumber the others. Moved lines, and those
    /// they pass, are written again over the whole sheet.
    fn rewrite_moved_lines(
        &mut self,
        store: &CellStore,
        shift: LineShift,
        count_max: usize,
    ) -> PlannedRoom {
        let LineShift::Move(moved) = shift else {
            return PlannedRoom::Fits;
        };
        let (from, landing) = (moved.from(), moved.landing());
        if from == landing {
            return PlannedRoom::Fits;
        }

        let first = from.first().min(landing.first());
        let count = from.last().max(landing.last()) - first + 1;
        let (first, size) = match shift.axis() {
            Axis::Row => ((first, 0), (count, self.column_count)),
            Axis::Column => ((0, first), (self.row_count, count)),
        };
        self.write_area(store, first, size, count_max)
    }
}

/// Takes the first step off `rest`, with its sheet. `None` when it isn't one.
fn read_step<'s>(rest: &mut &'s [u32]) -> Option<(u32, PlannedStep<'s>)> {
    let [kind, sheet] = read_numbers(rest)?;
    let axis_of = |is_column: u32| {
        if is_column == 0 {
            Axis::Row
        } else {
            Axis::Column
        }
    };

    let step = match kind {
        CELLS => {
            let [last_row, last_column, count] = read_numbers(rest)?;
            let length = usize_from_u32(count).checked_mul(2)?;
            let (cells, others) = rest.split_at_checked(length)?;
            *rest = others;
            PlannedStep::Cells {
                last: (last_row, last_column),
                cells: cells.as_chunks().0,
            }
        }
        AREA => {
            let [row, column, rows, columns] = read_numbers(rest)?;
            PlannedStep::Area {
                first: (row, column),
                size: (rows, columns),
            }
        }
        INSERT_LINES | REMOVE_LINES => {
            let [is_column, first, count] = read_numbers(rest)?;
            let shift = if kind == INSERT_LINES {
                LineShift::Insert
            } else {
                LineShift::Remove
            };
            let lines = Lines::new(axis_of(is_column), first, count);
            PlannedStep::Shift(lines.map(shift))
        }
        MOVE_LINES => {
            let [is_column, first, count, to] = read_numbers(rest)?;
            let lines = Lines::new(axis_of(is_column), first, count);
            let moved = lines.and_then(|from| LineMove::new(from, to));
            PlannedStep::Shift(moved.map(LineShift::Move))
        }
        NEW_SHEET => PlannedStep::NewSheet {
            size: read_numbers::<2>(rest)?.into(),
        },
        _ => return None,
    };

    Some((sheet, step))
}

fn read_numbers<const COUNT: usize>(rest: &mut &[u32]) -> Option<[u32; COUNT]> {
    let (&numbers, others) = rest.split_first_chunk()?;
    *rest = others;
    Some(numbers)
}

#[cfg(test)]
mod tests;
