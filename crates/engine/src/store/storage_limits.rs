use crate::sheet::cells::MAX_DENSE_CELLS;
use crate::sheet::spill::MAX_SPILL_OWNER_CELLS;
use crate::transfer::{Reader, TransferResult, Writer};

/// How many cells the sheets of a workbook may hold together in some forms.
/// Neither limit refuses a sheet: one past `dense` gets pages.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StorageLimits {
    /// Cells that spilled arrays and pivots fill.
    spilled: usize,
    /// Cells of dense sheets, empty ones included, as those take memory too.
    dense: usize,
}

impl StorageLimits {
    pub(super) const MAX: Self = Self {
        spilled: MAX_SPILL_OWNER_CELLS,
        dense: MAX_DENSE_CELLS,
    };

    fn new(spilled: usize, dense: usize) -> Self {
        Self {
            spilled: spilled.min(Self::MAX.spilled),
            dense: dense.min(Self::MAX.dense),
        }
    }

    #[cfg(test)]
    pub(super) fn with_dense_cells(self, dense: usize) -> Self {
        Self::new(self.spilled, dense)
    }

    #[cfg(test)]
    pub(super) fn with_spilled_cells(self, spilled: usize) -> Self {
        Self::new(spilled, self.dense)
    }

    pub(crate) const fn admit_spilled(self, cells: usize) -> bool {
        cells <= self.spilled
    }

    pub(super) const fn dense_cells_left(self, taken: usize) -> usize {
        self.dense.saturating_sub(taken)
    }

    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        Ok(Self::new(input.usize()?, input.usize()?))
    }

    pub(super) fn write_transfer(self, out: &mut Writer) {
        out.usize(self.spilled);
        out.usize(self.dense);
    }
}
