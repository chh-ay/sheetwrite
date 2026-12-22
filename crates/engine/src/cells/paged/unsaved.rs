//! The unsaved cells of a sheet, kept before an edit so that a refused one leaves
//! the same cells unsaved.

use rustc_hash::FxHashSet;

use super::{PagedStorage, SourceCell};
use crate::convert::{u32_from_usize, usize_from_u32};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UnsavedCell {
    row: u32,
    column: u32,
    /// The edit that the host confirms once it is saved.
    revision: u64,
}

impl PagedStorage {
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

        for &UnsavedCell {
            row,
            column,
            revision,
        } in before
        {
            let (row, column) = (usize_from_u32(row), usize_from_u32(column));
            let held = self.read(row, column);
            let source = SourceCell::new(held.kind, held.payload, held.style);
            let is_unsaved = self.write_dirty(row, column, source, revision);
            debug_assert!(is_unsaved, "there was room for the cell before the edit");
        }
    }
}
