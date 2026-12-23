//! How much memory the pages of a sheet take.

use super::PagedStorage;

impl PagedStorage {
    /// The cells that the loaded pages have room for, empty ones included.
    pub(in crate::cells) const fn cells_in_pages(&self) -> usize {
        (self.clean.len() - self.free_clean.len()) * self.chunk_rows
    }
}
