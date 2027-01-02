//! Structural row edits visit resident pages, never the logical sheet extent.

#[cfg(test)]
mod tests;

use crate::convert::usize_from_u32;
use crate::sorting::{key96, sort_by_key96};

use super::{CleanPage, Directory, PagedStorage, BITS_PER_WORD, FREE_SLOT};
use crate::slab_id::SlabId;

/// An edit maps the retained suffix `from..old_rows` to `to..new_rows`.
#[derive(Clone, Copy)]
pub(super) struct RowMove {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) old_rows: usize,
}

impl RowMove {
    fn start(self) -> usize {
        self.from.min(self.to)
    }

    const fn new_rows(self) -> usize {
        self.old_rows - self.from + self.to
    }

    fn source(self, row: usize) -> Option<usize> {
        if row < self.start() {
            Some(row)
        } else if row < self.to || row >= self.new_rows() {
            None
        } else {
            Some(row - self.to + self.from)
        }
    }

    fn destination(self, row: usize) -> Option<usize> {
        if row < self.start() {
            Some(row)
        } else if row < self.from {
            None
        } else {
            Some(row - self.from + self.to)
        }
    }
}

/// Low `len` bits, including the full-word case without shifting by 64.
const fn mask(length: usize) -> u64 {
    u64::MAX >> (BITS_PER_WORD - length)
}

/// Up to one word of loaded bits, possibly crossing a word boundary.
const fn read_bits(bits: &[u64], start: usize, length: usize) -> u64 {
    let word = start.div_euclid(BITS_PER_WORD);
    let shift = start % BITS_PER_WORD;
    let low = bits[word] >> shift;
    let high = if shift != 0 && shift + length > BITS_PER_WORD {
        bits[word + 1] << (BITS_PER_WORD - shift)
    } else {
        0
    };
    (low | high) & mask(length)
}

const fn write_bits(bits: &mut [u64], start: usize, value: u64, length: usize) {
    let word = start.div_euclid(BITS_PER_WORD);
    let shift = start % BITS_PER_WORD;
    let selected = mask(length);
    bits[word] = (bits[word] & !(selected << shift)) | (value << shift);
    if shift != 0 && shift + length > BITS_PER_WORD {
        let high = BITS_PER_WORD - shift;
        bits[word + 1] = (bits[word + 1] & !(selected >> high)) | (value >> high);
    }
}

fn copy_loaded(source: &[u64], from: usize, target: &mut [u64], to: usize, length: usize) {
    for done in (0..length).step_by(BITS_PER_WORD) {
        let take = (length - done).min(BITS_PER_WORD);
        write_bits(
            target,
            to + done,
            read_bits(source, from + done, take),
            take,
        );
    }
}

impl CleanPage {
    fn copy_rows(&mut self, source: &Self, from: usize, to: usize, length: usize) {
        let input = from..from + length;
        let output = to..to + length;
        self.kind[output.clone()].copy_from_slice(&source.kind[input.clone()]);
        self.payload[output.clone()].copy_from_slice(&source.payload[input.clone()]);
        self.style[output].copy_from_slice(&source.style[input]);
        copy_loaded(&source.loaded, from, &mut self.loaded, to, length);
    }
}

impl PagedStorage {
    fn clean_id(&self, column: usize, page: usize) -> Option<SlabId<CleanPage>> {
        let id = self.page_id(column, page);
        if id.is_none() {
            return None;
        }
        let clean = self.records[id].clean;
        clean.is_some().then_some(clean)
    }

    /// Source pages and their mapped destinations are the only pages an edit
    /// can change. Including both also clears pages vacated by a large move.
    fn moved_pages(&self, movement: RowMove) -> Vec<(usize, usize)> {
        let mut pages = Vec::new();
        for record in self.live_records().filter(|record| record.clean.is_some()) {
            let column = record.column as usize;
            let page = record.page as usize;
            let first = page * self.chunk_rows;
            let end = (first + self.chunk_rows).min(movement.old_rows);
            if end <= movement.start() {
                continue;
            }
            pages.push((column, page));
            let from = first.max(movement.from);
            if from < end {
                let to = from - movement.from + movement.to;
                let last = to + end - from - 1;
                pages.push((column, to.div_euclid(self.chunk_rows)));
                pages.push((column, last.div_euclid(self.chunk_rows)));
            }
        }
        pages.sort_unstable();
        pages.dedup();
        if movement.to > movement.from {
            pages.reverse();
        }
        pages
    }

    /// Fills `target`, a scratch page, with the rows that land on page `page`
    /// of column `column`. `moved_pages` lists pages against the move direction,
    /// so a source page is read before its own rows are replaced.
    fn moved_page(&self, column: usize, page: usize, movement: RowMove, target: &mut CleanPage) {
        target.reset();
        let first = page * self.chunk_rows;
        let end = (first + self.chunk_rows).min(movement.new_rows());
        let mut row = first;
        while row < end {
            let Some(source_row) = movement.source(row) else {
                row = movement.to.min(end);
                continue;
            };
            let (source_page, offset) = self.split(source_row);
            let boundary = if row < movement.start() {
                movement.start()
            } else {
                end
            };
            let length = (boundary - row)
                .min(self.chunk_rows - offset)
                .min(end - row);
            if let Some(clean) = self.clean_id(column, source_page) {
                target.copy_rows(&self.clean[clean], offset, row - first, length);
            }
            row += length;
        }
    }

    /// Attach without eviction: an edit must not evict a source it has yet to
    /// move. The next datasource load applies the clean-page budget again.
    fn store_moved_page(&mut self, column: usize, page: usize, source: &CleanPage) {
        let loaded = source.loaded.iter().any(|&word| word != 0);
        let existing = self.clean_id(column, page);
        if !loaded {
            if existing.is_some() {
                self.drop_moved_page(column, page);
            }
            return;
        }
        let clean = existing.unwrap_or_else(|| {
            let id = self.record_or_insert(column, page);
            let allocated = if let Some(reused) = self.free_clean.pop() {
                self.clean[reused].restore(self.chunk_rows);
                reused
            } else {
                let id = SlabId::next(&self.clean);
                self.clean.push(CleanPage::new(self.chunk_rows));
                id
            };
            self.attach_clean(id, allocated);
            allocated
        });
        self.clean[clean].copy_rows(source, 0, 0, self.chunk_rows);
    }

    /// Drops the clean page of (`column`, `page`), which a move left empty.
    fn drop_moved_page(&mut self, column: usize, page: usize) {
        let id = self.page_id(column, page);
        if self.records[id].is_evictable() {
            self.lru_unlink(id);
        }
        self.drop_clean(id);
    }

    /// Keep slot ids and their revision-list positions; only the block index
    /// and row offset change. Deleted slots leave their revision lists too.
    fn move_dirty_rows(&mut self, movement: RowMove) {
        let mut positions: Vec<_> = self
            .slots
            .iter()
            .zip(SlabId::all(&self.slots))
            .filter(|(slot, _)| slot.revision != FREE_SLOT)
            .map(|(slot, id)| {
                let (row, column) = self.slot_cell(slot);
                (column, row, id)
            })
            .collect();
        sort_by_key96(&mut positions, |&(column, row, id)| {
            key96(column as u32, row as u32, id.raw())
        });
        self.dirty = Directory::default();
        self.dirty_blocks.clear();
        self.free_dirty_blocks.clear();
        self.single_blocks.clear();
        self.free_single_blocks.clear();
        for (column, row, id) in positions {
            let Some(destination) = movement.destination(row) else {
                let slot = self.slots[id];
                self.remove_revision_slot(slot.revision, slot.revision_index);
                self.free_slot(id);
                continue;
            };
            self.insert_dirty(destination, column, id);
        }
    }

    /// Retain the prefix and move the suffix of a structural row edit in place.
    pub(in crate::cells) fn move_rows(&mut self, from: usize, to: usize, old_rows: usize) {
        let movement = RowMove { from, to, old_rows };
        let pages = self.moved_pages(movement);
        let mut scratch = CleanPage::new(self.chunk_rows);
        for (column, page) in pages {
            self.moved_page(column, page, movement, &mut scratch);
            self.store_moved_page(column, page, &scratch);
        }
        self.move_dirty_rows(movement);
    }

    pub(in crate::cells) fn unload(&mut self, row: usize, column: usize) {
        self.take_dirty(row, column);
        let (page, offset) = self.split(row);
        if let Some(clean) = self.clean_id(column, page) {
            let word = offset.div_euclid(BITS_PER_WORD);
            self.clean[clean].loaded[word] &= !(1 << (offset % BITS_PER_WORD));
        }
    }

    /// Inspect loaded bits without reading values or changing eviction order.
    /// Dirty edits count as loaded even when their clean source was evicted.
    pub(in crate::cells) fn range_loaded(
        &self,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
    ) -> bool {
        self.to_come.is_empty() || (c0..=c1).all(|column| self.column_loaded(column, r0, r1))
    }

    /// Whether every cell that comes from a source is here, in a sheet of this size.
    pub(in crate::cells) fn is_fully_loaded(&self, row_count: usize, column_count: usize) -> bool {
        if self.to_come.is_whole_sheet() {
            let cells = row_count.checked_mul(column_count);
            return cells.is_some_and(|all| self.loaded_cells() >= all);
        }

        self.to_come.areas().into_iter().all(|area| {
            let (first, last) = (area.first(), area.last());
            let (top, left) = (
                usize_from_u32(first.row.index()),
                usize_from_u32(first.col.index()),
            );
            if top >= row_count || left >= column_count {
                return true;
            }
            let bottom = usize_from_u32(last.row.index()).min(row_count - 1);
            let right = usize_from_u32(last.col.index()).min(column_count - 1);
            self.range_loaded(top, left, bottom, right)
        })
    }

    fn column_loaded(&self, column: usize, start: usize, end: usize) -> bool {
        let mut row = start;
        while row <= end {
            let (page, offset) = self.split(row);
            let length = (end - row).saturating_add(1).min(self.chunk_rows - offset);
            let clean = self.clean_id(column, page).map(|clean| &self.clean[clean]);
            let page_loaded = (0..length).step_by(BITS_PER_WORD).all(|done| {
                let take = (length - done).min(BITS_PER_WORD);
                let loaded =
                    clean.map_or(0, |source| read_bits(&source.loaded, offset + done, take));
                self.rows_known(column, row + done, !loaded & mask(take))
            });
            if !page_loaded {
                return false;
            }
            let Some(next) = row.checked_add(length) else {
                break;
            };
            row = next;
        }
        true
    }

    /// Whether every row of `column` that bit `i` of `missing` marks, row
    /// `first_row + i`, holds a dirty edit or belongs to the document.
    fn rows_known(&self, column: usize, first_row: usize, mut missing: u64) -> bool {
        while missing != 0 {
            let row = first_row + missing.trailing_zeros() as usize;
            if !self.is_dirty(row, column) && self.to_come.contains(row, column) {
                return false;
            }
            missing &= missing - 1;
        }
        true
    }
}
