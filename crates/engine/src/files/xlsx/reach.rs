//! In Excel every sheet has 1,048,576 rows. Here a reference that starts past a sheet's last cell is
//! `#REF!`, so a sheet has to reach as far as the formulas look.

use super::sheet_size::{SheetSize, PLACES_MAX};
use super::LoadProblem;
use crate::calc::{SHEET_COLS, SHEET_ROWS};
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::LoadedFormula;
use crate::store::CellStore;
use crate::types::CellRange;

/// Formulas read the part of a larger range past the sheet's end as blank, so its start is enough.
const WHOLE_RANGE_CELLS_MAX: u64 = 100_000;

/// Blank cells that a file gets beyond its own. With many more, a full sheet would no longer fit
/// among the dense ones and calculate more slowly.
pub(super) const BLANK_CELLS_MAX: usize = 2_000_000;

/// The size that each sheet of the store needs for the formulas that read it.
pub(super) struct Reach {
    sheets: Vec<SheetReach>,
}

struct SheetReach {
    size: SheetSize,
    /// Whether a formula reads a cell so far away that the sheet would get too large.
    is_exceeded: bool,
}

impl Reach {
    pub(super) fn of(formulas: &[Vec<LoadedFormula>], store: &CellStore) -> Self {
        let sheets = store.sheets.iter().map(|sheet| SheetReach {
            size: SheetSize {
                rows: sheet.cells.row_count(),
                columns: sheet.cells.n_cols(),
            },
            is_exceeded: false,
        });
        let mut reach = Self {
            sheets: sheets.collect(),
        };
        let entries = formulas
            .iter()
            .flatten()
            .filter_map(|formula| formula.entry.as_ref());
        for entry in entries {
            for cell in &entry.reads.cells {
                reach.extend(cell.sheet, cell.row, cell.column);
            }

            for range in &entry.reads.ranges {
                let (row, column) = corner_to_reach(range);
                reach.extend(range.sheet, row, column);
            }
        }

        reach
    }

    /// Leaves out a cell that doesn't fit, so that nearer ones still get their room.
    fn extend(&mut self, sheet: SheetHandle, row: u32, column: u32) {
        let Some(reach) = self.sheets.get_mut(sheet.index()) else {
            return;
        };

        let mut size = reach.size;
        size.reach(row, column);
        if size.cells() <= PLACES_MAX {
            reach.size = size;
        } else {
            reach.is_exceeded = true;
        }
    }

    pub(super) fn make_room(&self, store: &mut CellStore, problems: &mut Vec<LoadProblem>) {
        for (sheet, reach) in SheetHandle::enumerate(self.sheets.iter()) {
            let has_room = store.resize_rows(sheet.raw(), reach.size.rows)
                && store.resize_columns(sheet.raw(), reach.size.columns);
            if reach.is_exceeded || !has_room {
                let name = store.tabs.names()[sheet].clone();
                problems.push(LoadProblem::FarReference(name));
            }
        }
    }
}

fn corner_to_reach(range: &CellRange) -> (u32, u32) {
    let rows = u64::from(range.row_end - range.row_start) + 1;
    let columns = u64::from(range.col_end - range.col_start) + 1;
    // `1:1` would otherwise make the sheet as wide as Excel's.
    let has_no_end = range.row_end + 1 == SHEET_ROWS || range.col_end + 1 == SHEET_COLS;
    if rows * columns <= WHOLE_RANGE_CELLS_MAX && !has_no_end {
        (range.row_end, range.col_end)
    } else {
        (range.row_start, range.col_start)
    }
}

/// Makes each sheet as wide as its column settings. Nothing reads those columns yet, so every
/// formula has its room first, and a sheet that would take too much stays as it is.
pub(super) fn widen(store: &mut CellStore, last_columns: impl Iterator<Item = (SheetHandle, u32)>) {
    let mut spare = BLANK_CELLS_MAX;
    for (sheet, last_column) in last_columns {
        let cells = &store.sheets[sheet].cells;
        let width = usize_from_u32(last_column) + 1;
        let added = width.saturating_sub(cells.n_cols()) * cells.row_count();
        if (1..=spare).contains(&added) && store.resize_columns(sheet.raw(), width) {
            spare -= added;
        }
    }
}
