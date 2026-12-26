//! How much memory the pages of a sheet take, and how far down they reach.

use super::PagedStorage;

impl PagedStorage {
    /// The cells that the loaded pages have room for, empty ones included.
    pub(in crate::sheet::cells) const fn cells_in_pages(&self) -> usize {
        (self.clean.len() - self.free_clean.len()) * self.chunk_rows
    }

    /// The column after the last one that ever had a page or calculated block.
    pub(in crate::sheet::cells) fn columns_end(&self) -> usize {
        self.pages.columns.len().max(self.calculated.columns.len())
    }

    /// The row after the last page or calculated block of `column`. A local
    /// sheet holds nothing from there on.
    pub(in crate::sheet::cells) fn pages_end(&self, column: usize) -> usize {
        let pages = self.pages.blocks_end(column) << self.page_shift;
        let calculated = self.calculated.blocks_end(column) << self.calculated_shift;
        pages.max(calculated)
    }
}
