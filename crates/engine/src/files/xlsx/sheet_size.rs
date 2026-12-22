use crate::convert::usize_from_u32;

/// A sheet has at least one cell.
#[derive(Clone, Copy, Debug)]
pub(super) struct SheetSize {
    pub(super) rows: usize,
    pub(super) columns: usize,
}

impl SheetSize {
    pub(super) const ONE_CELL: Self = Self {
        rows: 1,
        columns: 1,
    };

    /// Makes room for the cell in this row and column.
    pub(super) fn reach(&mut self, row: u32, column: u32) {
        self.rows = self.rows.max(usize_from_u32(row) + 1);
        self.columns = self.columns.max(usize_from_u32(column) + 1);
    }

    pub(super) fn covering(self, rows: usize, columns: usize) -> Self {
        Self {
            rows: self.rows.max(rows),
            columns: self.columns.max(columns),
        }
    }

    pub(super) const fn cells(self) -> usize {
        self.rows.saturating_mul(self.columns)
    }
}
