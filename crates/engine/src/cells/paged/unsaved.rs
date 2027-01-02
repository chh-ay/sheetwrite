//! The unsaved cells of a sheet, kept before an edit so that a refused one leaves
//! the same cells unsaved.

use rustc_hash::FxHashSet;

use super::{PagedStorage, SourceCell};
use crate::convert::{u32_from_usize, usize_from_u32};

/// Set in the revision of an edit that only writes cells which an edit before it wrote,
/// as undo and redo do. They need no room: what they write was held already.
pub(crate) const NEEDS_NO_ROOM: u64 = 1 << 63;

/// The revision of cells that a rollback writes, until
/// [`PagedStorage::restore_unsaved`] replaces it.
pub(crate) const TAKEN_BACK: u64 = u64::MAX - 1;
const _: () = assert!(TAKEN_BACK & NEEDS_NO_ROOM != 0, "a rollback needs no room");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UnsavedCell {
    row: u32,
    column: u32,
    /// The edit that the host confirms once it is saved.
    revision: u64,
}

impl PagedStorage {
    /// How many more cells an edit with `revision` may leave unsaved.
    pub(super) fn room_for(&self, revision: u64) -> usize {
        if self.to_come.is_empty() || revision & NEEDS_NO_ROOM != 0 {
            return usize::MAX;
        }

        self.max_dirty_cells.saturating_sub(self.dirty_cells())
    }

    pub(in crate::cells) fn can_dirty_cell(
        &self,
        row: usize,
        column: usize,
        revision: u64,
    ) -> bool {
        self.is_dirty(row, column)
            || self.room_for(revision) > 0
            || !self.to_come.contains(row, column)
    }

    pub(in crate::cells) fn unsaved_cells(&self) -> Vec<UnsavedCell> {
        self.live_slots()
            .map(|slot| {
                let (row, column) = self.slot_cell(slot);
                UnsavedCell {
                    row: u32_from_usize(row),
                    column: u32_from_usize(column),
                    revision: slot.revision,
                }
            })
            .collect()
    }

    pub(in crate::cells) fn waits_for_save(&self, row: usize, column: usize) -> Option<u64> {
        let slot = self.dirty_slot(row, column)?;
        Some(self.slots[slot].revision)
    }

    pub(in crate::cells) fn restore_mark(
        &mut self,
        row: usize,
        column: usize,
        revision: Option<u64>,
    ) {
        let Some(waits_for) = revision else {
            self.mark_clean(row, column);
            return;
        };

        let held = self.read(row, column);
        let source = SourceCell::new(held.kind, held.payload, held.style);
        let is_unsaved = self.write_dirty(row, column, source, waits_for);
        debug_assert!(is_unsaved, "the cell was unsaved before the edit");
    }

    /// Makes `before` the unsaved cells. The cells hold what they held then.
    pub(in crate::cells) fn restore_unsaved(&mut self, before: &[UnsavedCell]) {
        let kept: FxHashSet<(u32, u32)> =
            before.iter().map(|cell| (cell.row, cell.column)).collect();
        let edited_since: Vec<(usize, usize)> = self
            .unsaved_places()
            .filter(|&(row, column)| !kept.contains(&(u32_from_usize(row), u32_from_usize(column))))
            .collect();
        for (row, column) in edited_since {
            self.mark_clean(row, column);
        }

        for cell in before {
            let (row, column) = (usize_from_u32(cell.row), usize_from_u32(cell.column));
            self.restore_mark(row, column, Some(cell.revision));
        }
    }
}
