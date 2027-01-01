use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// Rows times columns that a sheet can have. The engine numbers them with 32 bits. The last number
/// is left out, because it is also what a larger product becomes in WebAssembly.
pub(crate) const PLACES_MAX: usize = usize_from_u32(u32::MAX - 1);

/// Blank cells that a file gets beyond its own. With many more, a full sheet would no longer fit
/// among the dense ones and calculate more slowly.
const BLANK_CELLS_MAX: usize = 2_000_000;

/// Makes each sheet as wide as its column settings. One that would take too much stays as it is.
pub(crate) fn widen(store: &mut CellStore, last_columns: impl Iterator<Item = (SheetHandle, u32)>) {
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

/// A sheet has at least one cell.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SheetSize {
    pub(crate) rows: usize,
    pub(crate) columns: usize,
}

impl SheetSize {
    pub(crate) const ONE_CELL: Self = Self {
        rows: 1,
        columns: 1,
    };

    /// Makes room for the cell in this row and column.
    pub(crate) fn reach(&mut self, row: u32, column: u32) {
        self.rows = self.rows.max(usize_from_u32(row) + 1);
        self.columns = self.columns.max(usize_from_u32(column) + 1);
    }

    pub(crate) fn covering(self, rows: usize, columns: usize) -> Self {
        Self {
            rows: self.rows.max(rows),
            columns: self.columns.max(columns),
        }
    }

    pub(crate) const fn cells(self) -> usize {
        self.rows.saturating_mul(self.columns)
    }
}
