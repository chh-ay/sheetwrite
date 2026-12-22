use crate::cells::{MAX_DENSE_CELLS, MAX_LOCAL_PAGED_CELLS};
use crate::spill::MAX_SPILL_OWNER_CELLS;
use crate::transfer::{Reader, TransferResult, Writer};

/// How many cells the sheets of a workbook may hold together. A host can lower
/// the limits, but not raise them past the engine's own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StorageLimits {
    /// Cells that spilled arrays and pivots fill.
    spilled: usize,
    /// Cells of dense sheets, the host's `maxDenseCells`.
    dense: usize,
    /// Cells of sheets in local pages, empty ones included; the host's
    /// `maxLocalPagedCells`.
    local_paged: usize,
}

impl StorageLimits {
    pub(super) const MAX: Self = Self {
        spilled: MAX_SPILL_OWNER_CELLS,
        dense: MAX_DENSE_CELLS,
        local_paged: MAX_LOCAL_PAGED_CELLS,
    };

    fn new(spilled: usize, dense: usize, local_paged: usize) -> Self {
        Self {
            spilled: spilled.min(Self::MAX.spilled),
            dense: dense.min(Self::MAX.dense),
            local_paged: local_paged.min(Self::MAX.local_paged),
        }
    }

    pub(super) fn with_sheet_cells(self, dense: usize, local_paged: usize) -> Self {
        Self::new(self.spilled, dense, local_paged)
    }

    #[cfg(test)]
    pub(super) fn with_spilled_cells(self, spilled: usize) -> Self {
        Self::new(spilled, self.dense, self.local_paged)
    }

    pub(crate) const fn admit_spilled(self, cells: usize) -> bool {
        cells <= self.spilled
    }

    pub(super) const fn admit_dense(self, cells: usize) -> bool {
        cells <= self.dense
    }

    pub(super) const fn admit_local_paged(self, cells: usize) -> bool {
        cells <= self.local_paged
    }

    pub(super) const fn local_paged(self) -> usize {
        self.local_paged
    }

    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        Ok(Self::new(input.usize()?, input.usize()?, input.usize()?))
    }

    pub(super) fn write_transfer(self, out: &mut Writer) {
        out.usize(self.spilled);
        out.usize(self.dense);
        out.usize(self.local_paged);
    }
}
