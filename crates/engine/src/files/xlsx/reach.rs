//! In Excel every sheet has 1,048,576 rows. Here a reference that starts past a sheet's last cell is
//! `#REF!`, so a sheet has to reach as far as the formulas look.

use super::LoadProblem;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::LoadedFormula;
use crate::store::CellStore;
use crate::types::CellRange;

/// Formulas read the part of a larger range past the sheet's end as blank, so its start is enough.
/// `A1:A1048576` would otherwise make every sheet as long as Excel's.
const WHOLE_RANGE_CELLS_MAX: u64 = 100_000;

/// The rows and columns that formulas read of each sheet in the store.
pub(super) struct Reach(Vec<(usize, usize)>);

impl Reach {
    pub(super) fn of(formulas: &[Vec<LoadedFormula>], store: &CellStore) -> Self {
        let mut reach = Self(vec![(0, 0); store.sheets.len()]);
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

    fn extend(&mut self, sheet: SheetHandle, row: u32, column: u32) {
        if let Some(size) = self.0.get_mut(sheet.index()) {
            size.0 = size.0.max(usize_from_u32(row) + 1);
            size.1 = size.1.max(usize_from_u32(column) + 1);
        }
    }

    /// `sheets` have no cells yet, so that none has to move.
    pub(super) fn make_room(
        &self,
        store: &mut CellStore,
        sheets: &[SheetHandle],
        cells_max: usize,
        problems: &mut Vec<LoadProblem>,
    ) {
        for sheet in sheets {
            let cells = &store.sheets[*sheet].cells;
            let rows = self.0[sheet.index()].0.max(cells.row_count());
            let columns = self.0[sheet.index()].1.max(cells.n_cols());

            let fits = rows.saturating_mul(columns) <= cells_max
                && store.resize_rows(sheet.raw(), rows)
                && store.resize_columns(sheet.raw(), columns);
            if !fits {
                let name = store.sheet_names[*sheet].clone();
                problems.push(LoadProblem::FarReference(name));
            }
        }
    }
}

fn corner_to_reach(range: &CellRange) -> (u32, u32) {
    let rows = u64::from(range.row_end - range.row_start) + 1;
    let columns = u64::from(range.col_end - range.col_start) + 1;
    if rows * columns <= WHOLE_RANGE_CELLS_MAX {
        (range.row_end, range.col_end)
    } else {
        (range.row_start, range.col_start)
    }
}
