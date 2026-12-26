//! Structural column edits renumber records and blocks; no cell is copied.

use std::ops::Range;

use super::{
    Directory, PageRecord, PageState, PagedStorage, SlotBlock, FREE_ENTRY, FREE_SLOT, NONE,
};
use crate::slab_id::SlabId;

impl Directory {
    fn insert_columns(&mut self, at: usize, count: usize) {
        if at < self.columns.len() {
            self.columns
                .splice(at..at, std::iter::repeat_with(Vec::new).take(count));
        }
    }

    /// Removes the columns `at..at + count`. Their ids are already cleared, so
    /// their leaves are back on the free list.
    fn remove_columns(&mut self, at: usize, count: usize) {
        let end = (at + count).min(self.columns.len());
        if at < end {
            debug_assert!(
                self.columns[at..end]
                    .iter()
                    .flatten()
                    .all(|&leaf| leaf == NONE),
                "removed directory columns still hold blocks"
            );
            self.columns.drain(at..end);
        }
    }
}

impl PagedStorage {
    /// Shifts columns `at..` right by `count`. The last columns, `pushed_off`, go.
    /// Records, clean pages, dirty slots, pins and access order keep their ids.
    pub(in crate::cells) fn insert_cols(
        &mut self,
        at: usize,
        count: usize,
        pushed_off: Range<usize>,
    ) {
        if !pushed_off.is_empty() {
            self.delete_cols(pushed_off.start, pushed_off.len());
        }
        debug_assert!(
            !self.has_calculated(),
            "column edits drop calculated results first"
        );
        self.renumber_columns(|column| if column >= at { column + count } else { column });
        for directory in [&mut self.pages, &mut self.dirty, &mut self.calculated] {
            directory.insert_columns(at, count);
        }
    }

    /// Deletes columns `at..at + count`: their pages, pins and edits go, and
    /// later columns shift left. The eviction list stays in order, because
    /// renumbering keeps the order of the remaining columns.
    pub(in crate::cells) fn delete_cols(&mut self, at: usize, count: usize) {
        debug_assert!(
            !self.has_calculated(),
            "column edits drop calculated results first"
        );
        let deleted = at..at + count;
        self.drop_column_pages(&deleted);
        self.drop_column_edits(&deleted);
        self.renumber_columns(|column| {
            if column >= deleted.end {
                column - count
            } else {
                column
            }
        });
        for directory in [&mut self.pages, &mut self.dirty, &mut self.calculated] {
            directory.remove_columns(at, count);
        }
    }

    /// Frees the page records of `deleted` columns with their clean pages and pins.
    fn drop_column_pages(&mut self, deleted: &Range<usize>) {
        let records = &self.records;
        let kept = |&id: &SlabId<PageRecord>| !deleted.contains(&(records[id].column as usize));
        self.read_pins.retain(kept);
        self.viewport_pins.retain(kept);

        for id in SlabId::all(&self.records) {
            let record = &mut self.records[id];
            if record.state == PageState::Free || !deleted.contains(&(record.column as usize)) {
                continue;
            }
            let (was_evictable, resident) =
                (record.is_evictable(), record.state == PageState::Resident);
            record.pins = 0;
            if was_evictable {
                self.lru_unlink(id);
            }
            if resident {
                self.drop_clean(id);
            } else {
                self.release_if_empty(id);
            }
        }
    }

    fn drop_column_edits(&mut self, deleted: &Range<usize>) {
        for id in SlabId::all(&self.slots) {
            let slot = self.slots[id];
            // A free slot's block id may be stale: row moves rebuild the blocks.
            if slot.revision == FREE_SLOT {
                continue;
            }
            if deleted.contains(&self.slot_cell(&slot).1) {
                self.remove_revision_slot(slot.revision, slot.revision_index);
                self.free_slot(id);
            }
        }
        for id in SlabId::all(&self.dirty_blocks) {
            let block = &mut self.dirty_blocks[id];
            if block.column != FREE_ENTRY && deleted.contains(&(block.column as usize)) {
                block.offsets.clear();
                block.slots.clear();
                self.release_dirty_block(SlotBlock::Rows(id));
            }
        }
        for id in SlabId::all(&self.single_blocks) {
            let column = self.single_blocks[id].column;
            if column != FREE_ENTRY && deleted.contains(&(column as usize)) {
                self.release_dirty_block(SlotBlock::Single(id));
            }
        }
    }

    fn renumber_columns(&mut self, renumber: impl Fn(usize) -> usize) {
        for record in &mut self.records {
            if record.state != PageState::Free {
                record.column = renumber(record.column as usize) as u32;
            }
        }
        for block in &mut self.dirty_blocks {
            if block.column != FREE_ENTRY {
                block.column = renumber(block.column as usize) as u32;
            }
        }
        for single in &mut self.single_blocks {
            if single.column != FREE_ENTRY {
                single.column = renumber(single.column as usize) as u32;
            }
        }
    }
}
