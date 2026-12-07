//! Paged source storage. Three directories map a column and a row block to a
//! slab id, so every cell lookup is a chain of array indexes:
//!
//! - Page records, one per (column, chunk), hold the clean page, the pins and
//!   the eviction links. Clean pages hold reloadable datasource values and are
//!   the only state the byte budget evicts.
//! - Dirty blocks of [`DIRTY_BLOCK_ROWS`] rows hold the unacknowledged edits:
//!   per-band dirty bits and the dirty rows in order, each naming a flat slot.
//!   A block with one edit keeps no rows: the directory names its slot.
//!   Revision lists name the slots each write owns.
//! - Calculated blocks of at most 1,024 rows, and no more than a chunk, hold
//!   paged formula results.
//!
//! Dirty blocks have a fixed size and calculated blocks a bounded one, so
//! their memory follows the edits and results rather than the sheet extent.

use std::cell::Cell;

mod cols;
mod rows;

#[cfg(any(target_arch = "wasm32", test))]
use super::transfer::{all_source_kinds, source_kind, INVALID_SOURCE_KIND};
use super::{DirtyRowWrite, SourceCell, MAX_PAGE_CHUNK_ROWS};
use crate::derived::{decode_cell, encode_cell, ABSENT_TAG};
use crate::graph::DirtyRect;
use crate::memory::{
    MemoryOwnerStats, StoreMemoryStats, FORMULAS, PAGED_DIRTY_BITMAPS, PAGED_INDEXES, PAGED_KINDS,
    PAGED_LOADED_BITMAPS, PAGED_PAYLOADS, PAGED_STYLES,
};
use crate::transfer::Writer;
#[cfg(any(target_arch = "wasm32", test))]
use crate::transfer::{Reader, TransferResult};
use crate::types::{CellKey, KIND_EMPTY};

pub(super) const BITS_PER_WORD: usize = 64;

/// An absent page, block, slab entry or list link.
const NONE: u32 = u32::MAX;

/// The read window pins the page.
const READ_PIN: u8 = 1 << 0;
/// A rendered viewport band pins the page.
const VIEWPORT_PIN: u8 = 1 << 1;

/// The column of a free dirty or calculated block.
const FREE_ENTRY: u32 = u32::MAX;
/// The revision of a slot on the free list. Live writes never use revision 0.
const FREE_SLOT: u64 = 0;

const DIRTY_BLOCK_SHIFT: u32 = 12;
/// Rows per dirty block. Row offsets inside a block fit in a `u16`.
pub(super) const DIRTY_BLOCK_ROWS: usize = 1 << DIRTY_BLOCK_SHIFT;
/// log2 of the rows per dirty band: a block has one bit per band in a
/// `u64`, so 64 bands.
const DIRTY_BAND_SHIFT: u32 = DIRTY_BLOCK_SHIFT - u64::BITS.trailing_zeros();

/// Marks a block that holds one edit. In the dirty directory, the entry is
/// [`SINGLE`] and the edit's slot id; in that slot, `block` is [`SINGLE`]
/// and the id of its [`SingleBlock`]. Slot ids stay below it: 2^31 slots of
/// 32 bytes would take 64 GiB, so a tagged entry is never [`NONE`].
const SINGLE: u32 = 1 << 31;

/// log2 of the most rows a calculated block holds: 8 KiB of results.
const MAX_CALCULATED_BLOCK_SHIFT: u32 = 10;

#[inline]
pub(super) const fn bit(bits: &[u64], offset: usize) -> bool {
    bits[offset / BITS_PER_WORD] & (1 << (offset % BITS_PER_WORD)) != 0
}

/// Whether the `len` bits from `start` are all set, a word at a time.
pub(super) fn all_bits(bits: &[u64], start: usize, len: usize) -> bool {
    let mut offset = start;
    let end = start + len;
    while offset < end {
        let shift = offset % BITS_PER_WORD;
        let take = (BITS_PER_WORD - shift).min(end - offset);
        let mask = (u64::MAX >> (BITS_PER_WORD - take)) << shift;
        if bits[offset / BITS_PER_WORD] & mask != mask {
            return false;
        }
        offset += take;
    }
    true
}

#[inline]
const fn set_bit(bits: &mut [u64], offset: usize) {
    bits[offset / BITS_PER_WORD] |= 1 << (offset % BITS_PER_WORD);
}

/// Takes a free slab entry or appends `value`, returning its id.
fn allocate<T>(slab: &mut Vec<T>, free: &mut Vec<u32>, value: T) -> u32 {
    if let Some(id) = free.pop() {
        slab[id as usize] = value;
        return id;
    }

    slab.push(value);
    (slab.len() - 1) as u32
}

/// log2 of the block ids in one directory leaf.
const LEAF_SHIFT: u32 = 6;
/// Block ids per directory leaf: 256 B of ids.
const LEAF_IDS: usize = 1 << LEAF_SHIFT;

/// Maps (column, block) to a slab id or [`NONE`] through two levels:
/// `columns[col][block / LEAF_IDS]` names a leaf of [`LEAF_IDS`] ids in
/// `leaves`. A column's leaf list grows only to its highest touched block, and
/// a leaf is freed when its last id clears, so the directory follows the live
/// blocks rather than the extent a scroll has passed.
#[derive(Default)]
struct Directory {
    columns: Vec<Vec<u32>>,
    leaves: Vec<u32>,
    /// Live ids per leaf.
    leaf_ids: Vec<u32>,
    free_leaves: Vec<u32>,
}

impl Directory {
    #[inline]
    fn get(&self, col: usize, block: usize) -> u32 {
        let Some(leaves) = self.columns.get(col) else {
            return NONE;
        };

        match leaves.get(block >> LEAF_SHIFT) {
            None | Some(&NONE) => NONE,
            Some(&leaf) => self.leaves[leaf as usize * LEAF_IDS + (block & (LEAF_IDS - 1))],
        }
    }

    fn set(&mut self, col: usize, block: usize, id: u32) {
        if self.columns.len() <= col {
            self.columns.resize_with(col + 1, Vec::new);
        }

        let leaf_index = block >> LEAF_SHIFT;
        let leaves = &mut self.columns[col];
        if leaves.len() <= leaf_index {
            leaves.resize(leaf_index + 1, NONE);
        }

        if leaves[leaf_index] == NONE {
            let leaf = if let Some(reused) = self.free_leaves.pop() {
                reused
            } else {
                self.leaves.resize(self.leaves.len() + LEAF_IDS, NONE);
                self.leaf_ids.push(0);
                (self.leaf_ids.len() - 1) as u32
            };
            leaves[leaf_index] = leaf;
        }

        let leaf = leaves[leaf_index] as usize;
        let entry = &mut self.leaves[leaf * LEAF_IDS + (block & (LEAF_IDS - 1))];
        self.leaf_ids[leaf] += u32::from(*entry == NONE);
        *entry = id;
    }

    fn clear(&mut self, col: usize, block: usize) {
        let leaf_index = block >> LEAF_SHIFT;
        let leaf = self.columns[col][leaf_index] as usize;
        let entry = &mut self.leaves[leaf * LEAF_IDS + (block & (LEAF_IDS - 1))];
        if *entry == NONE {
            return;
        }

        *entry = NONE;
        self.leaf_ids[leaf] -= 1;

        if self.leaf_ids[leaf] == 0 {
            self.columns[col][leaf_index] = NONE;
            self.free_leaves.push(leaf as u32);
        }
    }

    fn add_memory_stats(&self, owner: &mut MemoryOwnerStats) {
        owner.add_vec::<Vec<u32>>(self.columns.len(), self.columns.capacity());
        for leaves in &self.columns {
            owner.add_vec::<u32>(leaves.len(), leaves.capacity());
        }
        owner.add_vec::<u32>(self.leaves.len(), self.leaves.capacity());
        owner.add_vec::<u32>(self.leaf_ids.len(), self.leaf_ids.capacity());
        owner.add_vec::<u32>(self.free_leaves.len(), self.free_leaves.capacity());
    }

    fn write_transfer(&self, out: &mut Writer) {
        out.usize(self.columns.len());
        for leaves in &self.columns {
            out.ints(leaves);
        }
        out.ints(&self.leaves);
        out.ints(&self.leaf_ids);
        out.ints(&self.free_leaves);
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let columns = (0..input.count()?)
            .map(|_| input.ints())
            .collect::<TransferResult<_>>()?;
        Ok(Self {
            columns,
            leaves: input.ints()?,
            leaf_ids: input.ints()?,
            free_leaves: input.ints()?,
        })
    }
}

/// Clean, reloadable source values of one page. Eviction frees the entry and
/// the next loaded page reuses its arrays. A free page that came through a
/// transfer has empty arrays until reuse allocates them.
#[derive(Default)]
pub(super) struct CleanPage {
    pub(super) kind: Vec<u8>,
    pub(super) payload: Vec<u64>,
    pub(super) style: Vec<u32>,
    pub(super) loaded: Vec<u64>,
}

impl CleanPage {
    // Row moves also call the `#[inline(always)]` page and dirty-cell helpers
    // in this file. With two callers, wasm-opt leaves them out of line unless
    // they are forced inline, and a page load that evicts then runs 6-8%
    // slower.
    #[inline(always)]
    fn new(rows: usize) -> Self {
        Self {
            kind: vec![KIND_EMPTY; rows],
            payload: vec![0; rows],
            style: vec![0; rows],
            loaded: vec![0; rows.div_ceil(BITS_PER_WORD)],
        }
    }

    /// Allocates the arrays of a free page whose rows a transfer dropped.
    fn restore(&mut self, rows: usize) {
        if self.kind.is_empty() {
            *self = Self::new(rows);
        }
    }

    fn reset(&mut self) {
        self.kind.fill(KIND_EMPTY);
        self.payload.fill(0);
        self.style.fill(0);
        self.loaded.fill(0);
    }

    const fn byte_len(&self) -> usize {
        self.kind.len()
            + self.payload.len() * std::mem::size_of::<u64>()
            + self.style.len() * std::mem::size_of::<u32>()
            + self.loaded.len() * std::mem::size_of::<u64>()
    }
}

/// What a page record holds. A record without a clean page lives only for its
/// pins; one with neither is freed.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum PageState {
    /// On the free list.
    Free,
    /// Holds pins and no clean page.
    Pinned,
    /// Holds a clean page, pinned or not.
    Resident,
}

impl PageState {
    #[cfg(any(target_arch = "wasm32", test))]
    fn from_transfer(value: u32) -> Option<Self> {
        [Self::Free, Self::Pinned, Self::Resident]
            .into_iter()
            .find(|&state| state as u32 == value)
    }
}

/// The low bit of an access stamp: set while the page sits on the eviction
/// list at that stamp. A read writes a new stamp with the bit clear, so the
/// bit also says the list position is still current.
const QUEUED: u64 = 1;

/// The access stamp for a clock value, not yet queued.
#[inline]
const fn stamp(access: u64) -> u64 {
    access << 1
}

/// The `(row, kind, payload, style)` of the `index`-th cell a column write lists.
pub(super) type ColumnCell<'a> = dyn Fn(usize) -> (usize, u8, u64, u32) + 'a;

/// One (column, chunk) of the page directory: its clean page, pins and
/// eviction links. A page is on the eviction list while it is resident and
/// unpinned.
struct PageRecord {
    col: u32,
    page: u32,
    clean: u32,
    prev: u32,
    next: u32,
    /// The access stamp: the clock value of the last access, shifted left
    /// once, and [`QUEUED`]. Reads move it through `&self`; the eviction list
    /// changes only under `&mut self`.
    last_access: Cell<u64>,
    state: PageState,
    pins: u8,
}

// There is one record per page of a paged sheet, so its size matters. The
// queued bit lives in the access stamp, so the record needs no second stamp.
const _: () = assert!(
    std::mem::size_of::<PageRecord>() == 32,
    "PageRecord changed size: measure, then update this number"
);

impl PageRecord {
    /// A new record starts as [`PageState::Pinned`] with no pins: its caller
    /// attaches a clean page or a pin before anything can free it.
    const fn new(col: u32, page: u32) -> Self {
        Self {
            col,
            page,
            clean: NONE,
            prev: NONE,
            next: NONE,
            last_access: Cell::new(0),
            state: PageState::Pinned,
            pins: 0,
        }
    }

    #[inline]
    fn is_evictable(&self) -> bool {
        self.state == PageState::Resident && self.pins == 0
    }

    /// The clock value of the last access.
    #[inline]
    const fn access(&self) -> u64 {
        self.last_access.get() >> 1
    }

    /// Eviction order: oldest access first, then directory position.
    #[inline]
    const fn eviction_key(&self) -> (u64, u32, u32) {
        (self.access(), self.col, self.page)
    }
}

/// The unacknowledged edits of one dirty block: the dirty row offsets in
/// order, their slot ids, and one dirty bit per band of rows. A clear band bit
/// answers a clean read without searching; a dirty read binary-searches the
/// offsets.
pub(crate) struct DirtyBlock {
    bands: u64,
    col: u32,
    block: u32,
    offsets: Vec<u16>,
    slots: Vec<u32>,
}

impl DirtyBlock {
    const fn new(col: u32, block: u32) -> Self {
        Self {
            bands: 0,
            col,
            block,
            offsets: Vec::new(),
            slots: Vec::new(),
        }
    }

    #[inline]
    const fn band_bit(offset: usize) -> u64 {
        1 << (offset >> DIRTY_BAND_SHIFT)
    }

    #[inline]
    fn position(&self, offset: usize) -> Result<usize, usize> {
        self.offsets.binary_search(&(offset as u16))
    }

    #[inline]
    fn slot(&self, offset: usize) -> Option<u32> {
        if self.bands & Self::band_bit(offset) == 0 {
            return None;
        }

        self.position(offset).ok().map(|at| self.slots[at])
    }

    #[inline(always)]
    fn insert(&mut self, offset: usize, slot: u32) {
        match self.position(offset) {
            Ok(at) => self.slots[at] = slot,
            Err(at) => {
                self.offsets.insert(at, offset as u16);
                self.slots.insert(at, slot);
                self.bands |= Self::band_bit(offset);
            }
        }
    }

    fn remove(&mut self, offset: usize) {
        let Ok(at) = self.position(offset) else {
            return;
        };

        self.offsets.remove(at);
        self.slots.remove(at);

        // Offsets are sorted, so another row of the same band would be a neighbor.
        let band = offset >> DIRTY_BAND_SHIFT;
        let shares_band = |neighbor: Option<&u16>| {
            neighbor.is_some_and(|&row| usize::from(row) >> DIRTY_BAND_SHIFT == band)
        };
        let before = at.checked_sub(1).and_then(|index| self.offsets.get(index));

        if !shares_band(before) && !shares_band(self.offsets.get(at)) {
            self.bands &= !Self::band_bit(offset);
        }
    }

    /// Keeps the rows whose slot `keep` accepts, then recomputes the band bits.
    fn retain(&mut self, mut keep: impl FnMut(u32) -> bool) {
        let mut kept = 0;

        for at in 0..self.slots.len() {
            if keep(self.slots[at]) {
                self.offsets[kept] = self.offsets[at];
                self.slots[kept] = self.slots[at];
                kept += 1;
            }
        }

        self.offsets.truncate(kept);
        self.slots.truncate(kept);
        self.rebuild_bands();
    }

    fn rebuild_bands(&mut self) {
        self.bands = self.offsets.iter().fold(0, |bands, &offset| {
            bands | Self::band_bit(usize::from(offset))
        });
    }
}

/// Where a dirty block that holds one edit sits. The edit's slot stands in
/// the directory, so the block keeps no rows: an isolated edit costs this,
/// its slot and its revision entry.
#[derive(Clone, Copy)]
struct SingleBlock {
    col: u32,
    block: u32,
}

// One per isolated unacknowledged edit of a paged sheet.
const _: () = assert!(
    std::mem::size_of::<SingleBlock>() == 8,
    "SingleBlock changed size: measure, then update this number"
);

const FREE_SINGLE_BLOCK: SingleBlock = SingleBlock {
    col: FREE_ENTRY,
    block: 0,
};

/// One unacknowledged edit and the revision that owns it.
#[derive(Clone, Copy)]
pub(crate) struct DirtySlot {
    pub(super) payload: u64,
    revision: u64,
    pub(super) style: u32,
    /// The dirty block holding the edit: a [`DirtyBlock`] id, or [`SINGLE`]
    /// and a [`SingleBlock`] id.
    block: u32,
    /// Position of this slot in its revision's slot list.
    revision_index: u32,
    /// Row offset inside the block.
    offset: u16,
    pub(super) kind: u8,
}

// One per unacknowledged edit of a paged sheet.
const _: () = assert!(
    std::mem::size_of::<DirtySlot>() == 32,
    "DirtySlot changed size: measure, then update this number"
);

/// A dirty block with row lists and the slot array it indexes.
#[derive(Clone, Copy)]
pub(crate) struct DirtyView<'a> {
    block: &'a DirtyBlock,
    slots: &'a [DirtySlot],
}

impl<'a> DirtyView<'a> {
    /// The edit at `offset` rows into the block.
    #[inline]
    pub(super) fn get(&self, offset: usize) -> Option<&'a DirtySlot> {
        let slots = self.slots;
        self.block.slot(offset).map(|id| &slots[id as usize])
    }
}

/// Paged formula results of one calculated block. [`ABSENT_TAG`] marks a row
/// without one.
struct CalculatedBlock {
    col: u32,
    block: u32,
    cells: u32,
    values: Vec<u64>,
}

/// The slot ids one revision owns, in write order.
struct RevisionSlots {
    revision: u64,
    slots: Vec<u32>,
}

/// What a borrowed run reads around one cell. Each part is bounded by its own
/// block: `*_first_row` is the block's first row in the column.
pub(super) struct RunView<'a> {
    /// Source rows from `source_first_row`: the clean page's, or a lone
    /// edit's when the run is that edit's row. Empty, with no loaded bits,
    /// without a clean page.
    pub(super) kinds: &'a [u8],
    pub(super) payloads: &'a [u64],
    pub(super) styles: &'a [u32],
    pub(super) loaded: Option<&'a [u64]>,
    pub(super) source_first_row: usize,
    /// The edits of a dirty block with row lists. A block that holds one
    /// edit has none: the run that starts before the edit ends there, and the
    /// edit's row is a run of its own that reads it as its source.
    pub(super) dirty: Option<DirtyView<'a>>,
    pub(super) dirty_first_row: usize,
    pub(super) calculated: &'a [u64],
    pub(super) calculated_first_row: usize,
    /// The first row after every part's block.
    pub(super) end_row: usize,
}

/// The loaded bit of a run that reads one lone edit.
static LONE_EDIT_LOADED: [u64; 1] = [1];

pub(super) struct PagedStorage {
    pub(super) chunk_rows: usize,
    page_shift: u32,
    /// log2 of the rows per calculated block.
    calculated_shift: u32,
    pub(super) byte_budget: usize,
    pub(super) max_dirty_cells: usize,
    pages: Directory,
    records: Vec<PageRecord>,
    free_records: Vec<u32>,
    clean: Vec<CleanPage>,
    free_clean: Vec<u32>,
    dirty: Directory,
    dirty_blocks: Vec<DirtyBlock>,
    free_dirty_blocks: Vec<u32>,
    single_blocks: Vec<SingleBlock>,
    free_single_blocks: Vec<u32>,
    slots: Vec<DirtySlot>,
    free_slots: Vec<u32>,
    /// Sorted by revision.
    revisions: Vec<RevisionSlots>,
    calculated: Directory,
    calculated_blocks: Vec<CalculatedBlock>,
    free_calculated_blocks: Vec<u32>,
    /// Sorted, deduplicated record ids.
    read_pins: Vec<u32>,
    /// Sorted, deduplicated record ids.
    viewport_pins: Vec<u32>,
    /// Pin replacement and acknowledgement scratch, empty between calls.
    scratch: Vec<u32>,
    /// The eviction list: evictable pages in order of the access each was
    /// queued at. A queued access is a lower bound of the page's own, so the
    /// first page whose stamp still has [`QUEUED`] is the least recent one.
    lru_head: u32,
    lru_tail: u32,
    clock: Cell<u64>,
    eviction_candidate_checks: u64,
    evictions: u64,
    /// A local sheet: one that does not fit the store's dense-cell limit. It has no
    /// datasource, so it never evicts, keeps no dirty overlay and counts
    /// every cell as loaded.
    pub(super) local: bool,
}

impl PagedStorage {
    /// A chunk holds a power of two of rows, so `chunk_rows` rounds up to
    /// one. A size above [`MAX_PAGE_CHUNK_ROWS`] is rejected before rounding,
    /// which could otherwise overflow to zero.
    pub(super) fn new(
        chunk_rows: usize,
        byte_budget: usize,
        max_dirty_cells: usize,
    ) -> Result<Self, String> {
        let rounded_chunk_rows = Some(chunk_rows.max(1))
            .filter(|&rows| rows <= MAX_PAGE_CHUNK_ROWS)
            .map(usize::next_power_of_two)
            .ok_or_else(|| {
                format!("paged sheet chunk of {chunk_rows} rows exceeds {MAX_PAGE_CHUNK_ROWS} rows")
            })?;

        Ok(Self {
            chunk_rows: rounded_chunk_rows,
            page_shift: rounded_chunk_rows.trailing_zeros(),
            calculated_shift: rounded_chunk_rows
                .trailing_zeros()
                .min(MAX_CALCULATED_BLOCK_SHIFT),
            byte_budget,
            max_dirty_cells,
            pages: Directory::default(),
            records: Vec::new(),
            free_records: Vec::new(),
            clean: Vec::new(),
            free_clean: Vec::new(),
            dirty: Directory::default(),
            dirty_blocks: Vec::new(),
            free_dirty_blocks: Vec::new(),
            single_blocks: Vec::new(),
            free_single_blocks: Vec::new(),
            slots: Vec::new(),
            free_slots: Vec::new(),
            revisions: Vec::new(),
            calculated: Directory::default(),
            calculated_blocks: Vec::new(),
            free_calculated_blocks: Vec::new(),
            read_pins: Vec::new(),
            viewport_pins: Vec::new(),
            scratch: Vec::new(),
            lru_head: NONE,
            lru_tail: NONE,
            clock: Cell::new(0),
            eviction_candidate_checks: 0,
            evictions: 0,
            local: false,
        })
    }

    /// Local storage with chunks of `chunk_rows` rows; see
    /// [`Self::local`].
    pub(super) fn new_local(chunk_rows: usize) -> Result<Self, String> {
        let mut storage = Self::new(chunk_rows, 0, 0)?;
        storage.local = true;
        Ok(storage)
    }

    /// The page index and the row offset inside it.
    #[inline]
    pub(super) const fn split(&self, row: usize) -> (usize, usize) {
        (row >> self.page_shift, row & (self.chunk_rows - 1))
    }

    #[inline]
    pub(super) fn page_id(&self, col: usize, page: usize) -> u32 {
        self.pages.get(col, page)
    }

    #[inline]
    fn clean_page(&self, row: usize, col: usize) -> (Option<&CleanPage>, usize) {
        let (page, offset) = self.split(row);
        let id = self.page_id(col, page);
        if id == NONE {
            return (None, offset);
        }

        let clean = self.records[id as usize].clean;
        ((clean != NONE).then(|| &self.clean[clean as usize]), offset)
    }

    #[inline(always)]
    fn record_or_insert(&mut self, col: usize, page: usize) -> u32 {
        let existing = self.page_id(col, page);
        if existing != NONE {
            return existing;
        }

        let record = PageRecord::new(col as u32, page as u32);
        let id = allocate(&mut self.records, &mut self.free_records, record);
        self.pages.set(col, page, id);
        id
    }

    /// Frees a record that holds no clean page and no pins.
    fn release_if_empty(&mut self, id: u32) {
        let record = &mut self.records[id as usize];
        if record.state == PageState::Resident || record.pins != 0 {
            return;
        }

        self.pages.clear(record.col as usize, record.page as usize);
        record.state = PageState::Free;
        self.free_records.push(id);
    }

    /// Returns a resident record's clean page to the free list. The record
    /// stays for its pins or is freed. The caller has unlinked it.
    #[inline(always)]
    fn drop_clean(&mut self, id: u32) {
        let record = &mut self.records[id as usize];
        self.free_clean.push(record.clean);
        record.clean = NONE;
        record.state = PageState::Pinned;
        self.release_if_empty(id);
    }

    /// Attaches a clean page to a record at a new access. The access is the
    /// newest, so an evictable page goes last on the eviction list.
    #[inline(always)]
    fn attach_clean(&mut self, id: u32, clean: u32) {
        let access = self.next_access();
        let record = &mut self.records[id as usize];
        record.clean = clean;
        record.state = PageState::Resident;
        record.last_access.set(stamp(access));

        if record.is_evictable() {
            record.last_access.set(stamp(access) | QUEUED);
            self.lru_link_after(id, self.lru_tail);
        }
    }

    fn live_records(&self) -> impl Iterator<Item = &PageRecord> {
        self.records
            .iter()
            .filter(|record| record.state != PageState::Free)
    }

    fn live_slots(&self) -> impl Iterator<Item = &DirtySlot> {
        self.slots.iter().filter(|slot| slot.revision != FREE_SLOT)
    }

    /// The (row, col) of a dirty slot.
    fn slot_cell(&self, slot: &DirtySlot) -> (usize, usize) {
        let (col, block) = if slot.block & SINGLE == 0 {
            let block = &self.dirty_blocks[slot.block as usize];
            (block.col, block.block)
        } else {
            let single = self.single_blocks[(slot.block & !SINGLE) as usize];
            (single.col, single.block)
        };
        let row = ((block as usize) << DIRTY_BLOCK_SHIFT) + usize::from(slot.offset);
        (row, col as usize)
    }

    pub(super) const fn chunk_bytes(&self) -> usize {
        let words = self.chunk_rows.div_ceil(BITS_PER_WORD);
        self.chunk_rows
            * (std::mem::size_of::<u8>() + std::mem::size_of::<u64>() + std::mem::size_of::<u32>())
            + words * std::mem::size_of::<u64>()
    }

    fn next_access(&self) -> u64 {
        let next = self.clock.get().wrapping_add(1);
        self.clock.set(next);
        next
    }

    fn lru_unlink(&mut self, id: u32) {
        let record = &mut self.records[id as usize];
        let (prev, next) = (record.prev, record.next);
        record.prev = NONE;
        record.next = NONE;

        if prev == NONE {
            self.lru_head = next;
        } else {
            self.records[prev as usize].next = next;
        }

        if next == NONE {
            self.lru_tail = prev;
        } else {
            self.records[next as usize].prev = prev;
        }
    }

    /// Links `id` after `prev`, or at the head when `prev` is [`NONE`].
    fn lru_link_after(&mut self, id: u32, prev: u32) {
        let next = if prev == NONE {
            self.lru_head
        } else {
            self.records[prev as usize].next
        };
        let record = &mut self.records[id as usize];
        record.prev = prev;
        record.next = next;

        if prev == NONE {
            self.lru_head = id;
        } else {
            self.records[prev as usize].next = id;
        }

        if next == NONE {
            self.lru_tail = id;
        } else {
            self.records[next as usize].prev = id;
        }
    }

    /// Queues an evictable page at its current access. The walk from the tail
    /// compares current accesses: a page it passes was read after `id`'s
    /// access, and every page before the stop was queued no later than it.
    /// Recently read or unpinned pages sort last, so the walk is short.
    fn lru_queue(&mut self, id: u32) {
        let record = &self.records[id as usize];
        record.last_access.set(record.last_access.get() | QUEUED);
        let key = record.eviction_key();
        let mut prev = self.lru_tail;

        while prev != NONE && self.records[prev as usize].eviction_key() > key {
            prev = self.records[prev as usize].prev;
        }

        self.lru_link_after(id, prev);
    }

    /// Records an access to a resident page: a new stamp, unless the page
    /// already holds the newest one. The eviction list does not change; it
    /// finds the moved stamp when the page reaches its head.
    #[inline]
    pub(super) fn touch(&self, id: u32) {
        if id == NONE {
            return;
        }

        let record = &self.records[id as usize];
        if record.state == PageState::Resident && record.access() != self.clock.get() {
            record.last_access.set(stamp(self.next_access()));
        }
    }

    pub(super) const fn resident_chunks(&self) -> usize {
        self.clean.len() - self.free_clean.len()
    }

    fn evict_for_chunk(&mut self) {
        if self.byte_budget == 0 {
            return;
        }

        let chunk_bytes = self.chunk_bytes();

        while (self.resident_chunks() + 1) * chunk_bytes > self.byte_budget {
            let candidate = self.lru_head;
            if candidate == NONE {
                break;
            }

            self.eviction_candidate_checks = self.eviction_candidate_checks.saturating_add(1);
            self.lru_unlink(candidate);

            if self.records[candidate as usize].last_access.get() & QUEUED == 0 {
                // Read since it was queued: it goes back at its new access.
                self.lru_queue(candidate);
                continue;
            }

            self.drop_clean(candidate);
            self.evictions = self.evictions.saturating_add(1);
        }
    }

    /// The clean page of (`col`, `page`), loading an empty one when absent.
    // Single-cell writes and column writes both load pages here. It is inlined
    // into each, for the reason given at `CleanPage::new`.
    #[inline(always)]
    fn ensure_clean(&mut self, col: usize, page: usize) -> &mut CleanPage {
        let id = self.record_or_insert(col, page);
        let existing = self.records[id as usize].clean;

        if existing != NONE {
            self.touch(id);
            return &mut self.clean[existing as usize];
        }

        self.evict_for_chunk();

        let clean = if let Some(reused) = self.free_clean.pop() {
            self.clean[reused as usize].restore(self.chunk_rows);
            self.clean[reused as usize].reset();
            reused
        } else {
            self.clean.push(CleanPage::new(self.chunk_rows));
            (self.clean.len() - 1) as u32
        };
        self.attach_clean(id, clean);
        &mut self.clean[clean as usize]
    }

    pub(super) fn clean_loaded(&self, row: usize, col: usize) -> bool {
        let (clean, offset) = self.clean_page(row, col);
        self.local || clean.is_some_and(|page| bit(&page.loaded, offset))
    }

    #[inline]
    fn dirty_block_id(&self, row: usize, col: usize) -> u32 {
        self.dirty.get(col, row >> DIRTY_BLOCK_SHIFT)
    }

    #[inline]
    fn dirty_slot(&self, row: usize, col: usize) -> Option<u32> {
        let offset = row & (DIRTY_BLOCK_ROWS - 1);
        match self.dirty_block_id(row, col) {
            NONE => None,
            entry if entry & SINGLE != 0 => {
                let slot = entry & !SINGLE;
                (usize::from(self.slots[slot as usize].offset) == offset).then_some(slot)
            }
            block => self.dirty_blocks[block as usize].slot(offset),
        }
    }

    pub(super) fn is_dirty(&self, row: usize, col: usize) -> bool {
        self.dirty_slot(row, col).is_some()
    }

    /// `(kind, payload, style, loaded, dirty)` of one source cell. Out of line
    /// so the dense branches of the cell accessors stay small.
    #[inline(never)]
    pub(super) fn read(&self, row: usize, col: usize) -> (u8, u64, u32, bool, bool) {
        if let Some(slot) = self.dirty_slot(row, col) {
            let cell = &self.slots[slot as usize];
            return (cell.kind, cell.payload, cell.style, true, true);
        }

        let (page, offset) = self.split(row);
        let id = self.page_id(col, page);
        if id == NONE {
            return (KIND_EMPTY, 0, 0, self.local, false);
        }

        let clean = self.records[id as usize].clean;
        if clean == NONE {
            return (KIND_EMPTY, 0, 0, self.local, false);
        }

        self.touch(id);
        let clean_page = &self.clean[clean as usize];

        if !bit(&clean_page.loaded, offset) {
            return (KIND_EMPTY, 0, 0, self.local, false);
        }

        (
            clean_page.kind[offset],
            clean_page.payload[offset],
            clean_page.style[offset],
            true,
            false,
        )
    }

    /// The clean page, dirty block and calculated block around (`row`, `col`).
    /// A run over it records one access to the clean page when `touch` is set.
    #[inline(never)]
    pub(super) fn run_view(&self, row: usize, col: usize, touch: bool) -> RunView<'_> {
        let (page, _) = self.split(row);
        let page_id = self.page_id(col, page);

        if touch {
            self.touch(page_id);
        }

        let clean = match page_id {
            NONE => NONE,
            id => self.records[id as usize].clean,
        };
        let dirty = self.dirty_block_id(row, col);
        let (calculated_index, calculated_offset) = self.calculated_split(row);
        let calculated = self.calculated.get(col, calculated_index);
        let clean_first_row = page << self.page_shift;
        let dirty_first_row = row & !(DIRTY_BLOCK_ROWS - 1);
        let calculated_first_row = row - calculated_offset;
        let end_row = (clean_first_row + self.chunk_rows)
            .min(dirty_first_row + DIRTY_BLOCK_ROWS)
            .min(calculated_first_row + self.calculated_rows());

        let mut view = RunView {
            kinds: &[],
            payloads: &[],
            styles: &[],
            loaded: None,
            source_first_row: clean_first_row,
            dirty: None,
            dirty_first_row,
            calculated: match calculated {
                NONE => &[],
                id => &self.calculated_blocks[id as usize].values,
            },
            calculated_first_row,
            end_row,
        };
        if clean != NONE {
            let page = &self.clean[clean as usize];
            view.kinds = &page.kind;
            view.payloads = &page.payload;
            view.styles = &page.style;
            view.loaded = Some(&page.loaded);
        }

        match dirty {
            NONE => {}
            entry if entry & SINGLE != 0 => {
                let edit = &self.slots[(entry & !SINGLE) as usize];
                let edit_row = dirty_first_row + usize::from(edit.offset);
                if row == edit_row {
                    view.kinds = std::slice::from_ref(&edit.kind);
                    view.payloads = std::slice::from_ref(&edit.payload);
                    view.styles = std::slice::from_ref(&edit.style);
                    view.loaded = Some(&LONE_EDIT_LOADED);
                    view.source_first_row = row;
                    view.end_row = row + 1;
                } else if row < edit_row {
                    view.end_row = end_row.min(edit_row);
                }
            }
            block => {
                view.dirty = Some(DirtyView {
                    block: &self.dirty_blocks[block as usize],
                    slots: &self.slots,
                });
            }
        }

        view
    }

    fn write_clean(&mut self, row: usize, col: usize, source: SourceCell) {
        let (page, offset) = self.split(row);
        let clean = self.ensure_clean(col, page);
        clean.kind[offset] = source.kind;
        clean.payload[offset] = source.payload;
        clean.style[offset] = source.style;
        set_bit(&mut clean.loaded, offset);
    }

    /// Writes unrevisioned cells of one column, in any row order. A clean row
    /// lands in its clean page, found or loaded once per run of rows on that
    /// page, so later rows of the run record no access: the page already has
    /// the newest one. A row with an unacknowledged edit follows `dirty`.
    /// Each written row loses its calculated result.
    ///
    /// `cell(index)` gives `(row, kind, payload, style)` for `index` in
    /// `0..len`. Taking it by `&dyn` keeps one copy of this loop: generic
    /// copies would be inlined into the dense block writers that call it and
    /// slow their dense paths.
    #[inline(never)]
    pub(super) fn write_column(
        &mut self,
        col: usize,
        len: usize,
        cell: &ColumnCell<'_>,
        dirty: DirtyRowWrite,
    ) {
        // (page, clean page index) of the run being written.
        let mut current: Option<(usize, usize)> = None;

        for index in 0..len {
            let (row, kind, payload, style) = cell(index);
            if let Some(slot) = self.dirty_slot(row, col) {
                if dirty == DirtyRowWrite::Update {
                    let cell = &mut self.slots[slot as usize];
                    cell.kind = kind;
                    cell.payload = payload;
                    cell.style = style;
                    self.remove_calculated(row, col);
                }
                continue;
            }

            let (page, offset) = self.split(row);
            let clean = match current {
                Some((current_page, clean)) if current_page == page => clean,
                _ => {
                    self.ensure_clean(col, page);
                    let clean = self.records[self.page_id(col, page) as usize].clean as usize;
                    current = Some((page, clean));
                    clean
                }
            };

            let target = &mut self.clean[clean];
            target.kind[offset] = kind;
            target.payload[offset] = payload;
            target.style[offset] = style;
            set_bit(&mut target.loaded, offset);

            if self.has_calculated() {
                self.remove_calculated(row, col);
            }
        }
    }

    pub(super) const fn dirty_cells(&self) -> usize {
        self.slots.len() - self.free_slots.len()
    }

    pub(super) fn can_dirty_cell(&self, row: usize, col: usize) -> bool {
        self.local || self.is_dirty(row, col) || self.dirty_cells() < self.max_dirty_cells
    }

    pub(super) fn can_dirty_rect(&self, r0: usize, c0: usize, rows: usize, cols: usize) -> bool {
        if self.local {
            return true;
        }

        let mut additional = 0usize;

        for col in c0..c0 + cols {
            for row in r0..r0 + rows {
                if self.is_dirty(row, col) {
                    continue;
                }

                additional += 1;

                if self.dirty_cells() + additional > self.max_dirty_cells {
                    return false;
                }
            }
        }

        true
    }

    /// Reserves slot and revision-list room for `additional` new dirty cells
    /// and `written` writes under `revision`.
    pub(super) fn reserve_dirty(
        &mut self,
        additional: usize,
        written: usize,
        revision: u64,
    ) -> bool {
        if self.dirty_cells().saturating_add(additional) > self.max_dirty_cells
            || self.slots.try_reserve(additional).is_err()
        {
            return false;
        }

        let Some(list) = self.revision_list(revision) else {
            return false;
        };

        self.revisions[list].slots.try_reserve(written).is_ok()
    }

    pub(super) fn prepare_dirty_rect(&mut self, rect: DirtyRect, revision: u64) -> bool {
        if self.local {
            return true;
        }

        let rows = rect.row_start as usize..=rect.row_end as usize;
        let cols = rect.col_start as usize..=rect.col_end as usize;
        let cells = (rows.end() - rows.start() + 1).saturating_mul(cols.end() - cols.start() + 1);
        let additional = cols
            .flat_map(|col| rows.clone().map(move |row| (row, col)))
            .filter(|&(row, col)| !self.is_dirty(row, col))
            .count();
        self.reserve_dirty(additional, cells, revision)
    }

    pub(super) fn prepare_dirty_cells(&mut self, cells: &[(usize, usize)], revision: u64) -> bool {
        if self.local {
            return true;
        }

        let additional = cells
            .iter()
            .filter(|&&(row, col)| !self.is_dirty(row, col))
            .count();
        self.reserve_dirty(additional, cells.len(), revision)
    }

    /// The index of `revision`'s slot list, inserting an empty one when absent.
    fn revision_list(&mut self, revision: u64) -> Option<usize> {
        match self
            .revisions
            .binary_search_by_key(&revision, |list| list.revision)
        {
            Ok(index) => Some(index),
            Err(index) => {
                self.revisions.try_reserve(1).ok()?;
                self.revisions.insert(
                    index,
                    RevisionSlots {
                        revision,
                        slots: Vec::new(),
                    },
                );
                Some(index)
            }
        }
    }

    fn reserve_revision_slot(&mut self, revision: u64, slot: u32) -> Option<u32> {
        let list = self.revision_list(revision)?;
        let slots = &mut self.revisions[list].slots;
        slots.try_reserve(1).ok()?;
        slots.push(slot);
        Some((slots.len() - 1) as u32)
    }

    #[inline(always)]
    fn remove_revision_slot(&mut self, revision: u64, index: u32) {
        let Ok(list) = self
            .revisions
            .binary_search_by_key(&revision, |list| list.revision)
        else {
            return;
        };

        let slots = &mut self.revisions[list].slots;
        slots.swap_remove(index as usize);

        if let Some(&moved) = slots.get(index as usize) {
            self.slots[moved as usize].revision_index = index;
        }

        if slots.is_empty() {
            self.revisions.remove(list);
        }
    }

    /// Files `slot`, a new edit at (`row`, `col`), in its dirty block. A
    /// block's first edit goes in the directory alone; its second gives the
    /// block row lists.
    #[inline(always)]
    fn insert_dirty(&mut self, row: usize, col: usize, slot: u32) {
        let index = row >> DIRTY_BLOCK_SHIFT;
        let offset = row & (DIRTY_BLOCK_ROWS - 1);
        let block = match self.dirty.get(col, index) {
            NONE => {
                self.dirty.set(col, index, SINGLE | slot);
                let single = SingleBlock {
                    col: col as u32,
                    block: index as u32,
                };
                let id = allocate(
                    &mut self.single_blocks,
                    &mut self.free_single_blocks,
                    single,
                );
                SINGLE | id
            }
            entry if entry & SINGLE != 0 => self.add_block_rows(entry & !SINGLE),
            block => block,
        };

        let cell = &mut self.slots[slot as usize];
        cell.block = block;
        cell.offset = offset as u16;
        if block & SINGLE == 0 {
            self.dirty_blocks[block as usize].insert(offset, slot);
        }
    }

    /// Gives the block whose only edit is `first` row lists, before it takes
    /// a second edit, and returns its [`DirtyBlock`] id. Once per block, so
    /// out of line.
    #[cold]
    #[inline(never)]
    fn add_block_rows(&mut self, first: u32) -> u32 {
        let cell = self.slots[first as usize];
        let SingleBlock { col, block: index } = self.free_single_block(cell.block);
        let mut block = DirtyBlock::new(col, index);
        block.insert(usize::from(cell.offset), first);
        let id = allocate(&mut self.dirty_blocks, &mut self.free_dirty_blocks, block);
        self.dirty.set(col as usize, index as usize, id);
        self.slots[first as usize].block = id;
        id
    }

    /// Puts the [`SingleBlock`] a slot's tagged `block` names on the free
    /// list and returns where it was.
    fn free_single_block(&mut self, block: u32) -> SingleBlock {
        let id = block & !SINGLE;
        self.free_single_blocks.push(id);
        std::mem::replace(&mut self.single_blocks[id as usize], FREE_SINGLE_BLOCK)
    }

    /// Frees a dirty block that holds no edit. A slot's `block` naming a
    /// [`SingleBlock`] is freed always: its caller has removed the only edit.
    fn release_dirty_block(&mut self, id: u32) {
        if id & SINGLE != 0 {
            let single = self.free_single_block(id);
            self.dirty.clear(single.col as usize, single.block as usize);
            return;
        }

        let block = &mut self.dirty_blocks[id as usize];
        if !block.slots.is_empty() {
            return;
        }

        self.dirty.clear(block.col as usize, block.block as usize);
        *block = DirtyBlock::new(FREE_ENTRY, 0);
        self.free_dirty_blocks.push(id);
    }

    fn free_slot(&mut self, slot: u32) {
        self.slots[slot as usize].revision = FREE_SLOT;
        self.free_slots.push(slot);
    }

    fn write_dirty(&mut self, row: usize, col: usize, source: SourceCell, revision: u64) -> bool {
        let SourceCell {
            kind,
            payload,
            style,
        } = source;
        debug_assert_ne!(
            revision, FREE_SLOT,
            "a written cell needs a revision, not the free mark"
        );

        if let Some(slot) = self.dirty_slot(row, col) {
            let cell = self.slots[slot as usize];

            let revision_index = if cell.revision == revision {
                cell.revision_index
            } else {
                let Some(index) = self.reserve_revision_slot(revision, slot) else {
                    return false;
                };
                self.remove_revision_slot(cell.revision, cell.revision_index);
                index
            };

            self.slots[slot as usize] = DirtySlot {
                payload,
                revision,
                style,
                revision_index,
                kind,
                ..cell
            };
            return true;
        }

        if self.dirty_cells() >= self.max_dirty_cells || self.slots.try_reserve(1).is_err() {
            return false;
        }

        let cell = DirtySlot {
            payload,
            revision,
            style,
            block: NONE,
            revision_index: 0,
            offset: 0,
            kind,
        };
        let slot = allocate(&mut self.slots, &mut self.free_slots, cell);

        let Some(revision_index) = self.reserve_revision_slot(revision, slot) else {
            self.free_slot(slot);
            return false;
        };

        self.slots[slot as usize].revision_index = revision_index;
        self.insert_dirty(row, col, slot);
        true
    }

    /// Writes a source cell: a revisioned write lands in the dirty overlay, an
    /// unrevisioned one updates a dirty cell in place or the clean page.
    #[inline(never)]
    pub(super) fn write(
        &mut self,
        row: usize,
        col: usize,
        source: SourceCell,
        dirty_revision: Option<u64>,
    ) -> bool {
        // A local sheet has no datasource to acknowledge an edit against.
        if let Some(revision) = dirty_revision.filter(|_| !self.local) {
            return self.write_dirty(row, col, source, revision);
        }

        if let Some(slot) = self.dirty_slot(row, col) {
            let cell = &mut self.slots[slot as usize];
            cell.kind = source.kind;
            cell.payload = source.payload;
            cell.style = source.style;
        } else {
            self.write_clean(row, col, source);
        }

        true
    }

    #[inline(never)]
    pub(super) fn hydrate(&mut self, row: usize, col: usize, source: SourceCell) -> bool {
        if self.is_dirty(row, col) {
            return false;
        }

        self.write_clean(row, col, source);
        true
    }

    pub(super) fn mark_clean(&mut self, row: usize, col: usize) -> bool {
        let Some(slot) = self.dirty_slot(row, col) else {
            return false;
        };

        let cell = self.slots[slot as usize];
        self.remove_revision_slot(cell.revision, cell.revision_index);
        if cell.block & SINGLE == 0 {
            self.dirty_blocks[cell.block as usize].remove(usize::from(cell.offset));
        }
        self.release_dirty_block(cell.block);
        self.free_slot(slot);
        self.write_clean(
            row,
            col,
            SourceCell::new(cell.kind, cell.payload, cell.style),
        );
        true
    }

    /// Cleans every cell `revision` still owns. Its slots are released first and
    /// each touched block compacts its rows once; then the values become clean.
    pub(super) fn acknowledge_revision(&mut self, revision: u64) {
        let Ok(list) = self
            .revisions
            .binary_search_by_key(&revision, |list| list.revision)
        else {
            return;
        };

        let owned = self.revisions.remove(list).slots;
        let mut touched = std::mem::take(&mut self.scratch);

        for &slot in &owned {
            touched.push(self.slots[slot as usize].block);
            self.free_slot(slot);
        }

        touched.sort_unstable();
        touched.dedup();

        for &block in touched.iter().filter(|&&block| block & SINGLE == 0) {
            let slots = &self.slots;
            self.dirty_blocks[block as usize]
                .retain(|slot| slots[slot as usize].revision != FREE_SLOT);
        }

        // Freed slots keep their values, and writing clean values allocates
        // no slot, so the owned slots still describe their cells here. Blocks
        // are released afterwards because the slots name them.
        for slot in owned {
            let cell = self.slots[slot as usize];
            let (row, col) = self.slot_cell(&cell);
            self.write_clean(
                row,
                col,
                SourceCell::new(cell.kind, cell.payload, cell.style),
            );
        }

        for &block in &touched {
            self.release_dirty_block(block);
        }

        touched.clear();
        self.scratch = touched;
    }

    /// Appends the page record of (`col`, `page`) to `next`. The pin
    /// replacement removes duplicates.
    fn collect_pin(&mut self, col: usize, page: usize, next: &mut Vec<u32>) {
        next.push(self.record_or_insert(col, page));
    }

    pub(super) fn pin_read_window(&mut self, start: usize, end: usize, rows: &[u32], cols: &[u32]) {
        let mut next = std::mem::take(&mut self.scratch);

        for &col in cols {
            if rows.is_empty() {
                if start < end {
                    for page in start >> self.page_shift..=(end - 1) >> self.page_shift {
                        self.collect_pin(col as usize, page, &mut next);
                    }
                }
            } else {
                for &row in rows {
                    self.collect_pin(col as usize, row as usize >> self.page_shift, &mut next);
                }
            }
        }

        let access = self.next_access();
        let previous = std::mem::replace(&mut self.read_pins, next);
        self.replace_pins(previous, READ_PIN);

        for &id in &self.read_pins {
            let record = &self.records[id as usize];
            if record.state == PageState::Resident {
                record.last_access.set(stamp(access));
            }
        }

        // These pages share one access. Moving the clock on makes a later read
        // of any of them a newer access, as it is for a page that has the
        // newest access alone.
        self.next_access();
    }

    pub(super) fn pin_viewport_bands(&mut self, bands: &[u32]) {
        let mut next = std::mem::take(&mut self.scratch);

        for &[r0, r1, c0, c1] in bands.as_chunks::<4>().0 {
            let [first_row, end_row, first_col, end_col] =
                [r0 as usize, r1 as usize, c0 as usize, c1 as usize];
            if first_row >= end_row {
                continue;
            }

            for col in first_col..end_col {
                for page in first_row >> self.page_shift..=(end_row - 1) >> self.page_shift {
                    self.collect_pin(col, page, &mut next);
                }
            }
        }

        let previous = std::mem::replace(&mut self.viewport_pins, next);
        self.replace_pins(previous, VIEWPORT_PIN);
    }

    /// Moves `pin` from `previous` to the pages of the current list for `pin`,
    /// which it sorts and deduplicates. Unpinned resident pages return to
    /// eviction order; newly pinned ones leave it.
    fn replace_pins(&mut self, mut previous: Vec<u32>, pin: u8) {
        let mut current = if pin == READ_PIN {
            std::mem::take(&mut self.read_pins)
        } else {
            std::mem::take(&mut self.viewport_pins)
        };
        current.sort_unstable();
        current.dedup();

        for &id in &previous {
            if current.binary_search(&id).is_ok() {
                continue;
            }

            let record = &mut self.records[id as usize];
            record.pins &= !pin;

            if record.is_evictable() {
                self.lru_queue(id);
            }

            self.release_if_empty(id);
        }

        for &id in &current {
            let record = &mut self.records[id as usize];
            let was_evictable = record.is_evictable();
            record.pins |= pin;

            if was_evictable {
                self.lru_unlink(id);
            }
        }

        if pin == READ_PIN {
            self.read_pins = current;
        } else {
            self.viewport_pins = current;
        }

        previous.clear();
        self.scratch = previous;
    }

    pub(super) const fn has_calculated(&self) -> bool {
        self.calculated_blocks.len() > self.free_calculated_blocks.len()
    }

    /// The calculated block index of `row` and the row offset inside it.
    #[inline]
    const fn calculated_split(&self, row: usize) -> (usize, usize) {
        let rows = self.calculated_rows();
        (row >> self.calculated_shift, row & (rows - 1))
    }

    #[inline]
    pub(super) const fn calculated_rows(&self) -> usize {
        1 << self.calculated_shift
    }

    #[inline(never)]
    pub(super) fn calculated_at(&self, row: usize, col: usize) -> Option<(u8, u64)> {
        let (index, offset) = self.calculated_split(row);
        let block = self.calculated.get(col, index);
        if block == NONE {
            return None;
        }

        let value = self.calculated_blocks[block as usize].values[offset];
        (value != ABSENT_TAG).then(|| decode_cell(value))
    }

    /// The calculated block of (`col`, `index`), allocating it when absent.
    /// `None` when memory runs out.
    fn calculated_block_or_insert(&mut self, col: usize, index: usize) -> Option<u32> {
        let existing = self.calculated.get(col, index);
        if existing != NONE {
            return Some(existing);
        }

        let rows = self.calculated_rows();
        let mut values = Vec::new();
        if values.try_reserve_exact(rows).is_err() || self.calculated_blocks.try_reserve(1).is_err()
        {
            return None;
        }

        values.resize(rows, ABSENT_TAG);
        let block = CalculatedBlock {
            col: col as u32,
            block: index as u32,
            cells: 0,
            values,
        };
        let id = allocate(
            &mut self.calculated_blocks,
            &mut self.free_calculated_blocks,
            block,
        );
        self.calculated.set(col, index, id);
        Some(id)
    }

    #[inline(never)]
    pub(super) fn set_calculated(
        &mut self,
        row: usize,
        col: usize,
        kind: u8,
        payload: u64,
    ) -> bool {
        let (index, offset) = self.calculated_split(row);
        let Some(id) = self.calculated_block_or_insert(col, index) else {
            return false;
        };

        let block = &mut self.calculated_blocks[id as usize];
        let value = &mut block.values[offset];
        block.cells += u32::from(*value == ABSENT_TAG);
        *value = encode_cell(kind, payload);
        true
    }

    /// Allocates the calculated blocks an inclusive rectangle of results needs,
    /// so writing them cannot fail. Unused blocks are released by
    /// [`Self::compact_calculated`].
    pub(super) fn reserve_calculated(
        &mut self,
        r0: usize,
        c0: usize,
        r1: usize,
        c1: usize,
    ) -> bool {
        for col in c0..=c1 {
            for index in r0 >> self.calculated_shift..=r1 >> self.calculated_shift {
                if self.calculated_block_or_insert(col, index).is_none() {
                    return false;
                }
            }
        }

        true
    }

    #[inline(never)]
    pub(super) fn remove_calculated(&mut self, row: usize, col: usize) {
        let (index, offset) = self.calculated_split(row);
        let id = self.calculated.get(col, index);
        if id == NONE {
            return;
        }

        let block = &mut self.calculated_blocks[id as usize];
        let value = &mut block.values[offset];
        if *value == ABSENT_TAG {
            return;
        }

        *value = ABSENT_TAG;
        block.cells -= 1;

        if block.cells == 0 {
            self.free_calculated_block(id);
        }
    }

    fn free_calculated_block(&mut self, id: u32) {
        let block = &mut self.calculated_blocks[id as usize];
        self.calculated
            .clear(block.col as usize, block.block as usize);
        block.col = FREE_ENTRY;
        block.values = Vec::new();
        self.free_calculated_blocks.push(id);
    }

    /// Releases calculated blocks that hold no result.
    pub(super) fn compact_calculated(&mut self) {
        for id in 0..self.calculated_blocks.len() as u32 {
            let block = &self.calculated_blocks[id as usize];
            if block.col != FREE_ENTRY && block.cells == 0 {
                self.free_calculated_block(id);
            }
        }
    }

    pub(super) fn clear_calculated(&mut self) {
        if self.has_calculated() {
            self.calculated = Directory::default();
            self.calculated_blocks = Vec::new();
            self.free_calculated_blocks = Vec::new();
        }
    }

    fn live_calculated(&self) -> impl Iterator<Item = &CalculatedBlock> {
        self.calculated_blocks
            .iter()
            .filter(|block| block.col != FREE_ENTRY)
    }

    /// Visits every physical payload: clean pages, including rows a dirty
    /// slot shadows, dirty slots and calculated results.
    pub(super) fn visit_payloads(&self, mut visit: impl FnMut(u64)) {
        for record in self.live_records() {
            if record.clean != NONE {
                for &payload in &self.clean[record.clean as usize].payload {
                    visit(payload);
                }
            }
        }

        for block in self.live_calculated() {
            for &value in &block.values {
                if value != ABSENT_TAG {
                    visit(value);
                }
            }
        }

        for slot in self.live_slots() {
            visit(slot.payload);
        }
    }

    pub(super) fn remap_payloads(&mut self, mut remap: impl FnMut(&mut u64)) {
        for record in self
            .records
            .iter()
            .filter(|record| record.state == PageState::Resident)
        {
            for payload in &mut self.clean[record.clean as usize].payload {
                remap(payload);
            }
        }

        for block in self
            .calculated_blocks
            .iter_mut()
            .filter(|block| block.col != FREE_ENTRY)
        {
            for value in &mut block.values {
                if *value != ABSENT_TAG {
                    remap(value);
                }
            }
        }

        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.revision != FREE_SLOT)
        {
            remap(&mut slot.payload);
        }
    }

    /// Clean loaded cells a dirty slot does not shadow, as `(row, col, page, offset)`.
    fn visible_clean_cells(&self) -> impl Iterator<Item = (usize, usize, &CleanPage, usize)> {
        self.live_records()
            .filter(|record| record.clean != NONE)
            .flat_map(move |record| {
                let clean = &self.clean[record.clean as usize];
                let col = record.col as usize;
                let first_row = (record.page as usize) << self.page_shift;
                (0..self.chunk_rows).filter_map(move |offset| {
                    let row = first_row + offset;
                    let visible = bit(&clean.loaded, offset) && !self.is_dirty(row, col);
                    visible.then_some((row, col, clean, offset))
                })
            })
    }

    pub(super) fn persisted_coordinates(&self) -> Vec<CellKey> {
        let mut coordinates: Vec<CellKey> = self
            .visible_clean_cells()
            .filter(|&(_, _, clean, offset)| {
                clean.kind[offset] != KIND_EMPTY || clean.style[offset] != 0
            })
            .map(|(row, col, _, _)| (row as u32, col as u32))
            .collect();

        coordinates.extend(
            self.live_slots()
                .filter(|slot| slot.kind != KIND_EMPTY || slot.style != 0)
                .map(|slot| {
                    let (row, col) = self.slot_cell(slot);
                    (row as u32, col as u32)
                }),
        );
        coordinates
    }

    pub(super) fn dirty_coordinates(&self) -> Vec<f64> {
        let mut keys: Vec<(usize, usize)> =
            self.live_slots().map(|slot| self.slot_cell(slot)).collect();
        keys.sort_unstable();

        let mut coordinates = Vec::with_capacity(keys.len().saturating_mul(2));
        for (row, col) in keys {
            coordinates.push(row as f64);
            coordinates.push(col as f64);
        }

        coordinates
    }

    /// Clean page bytes, the quantity the byte budget limits.
    pub(super) fn byte_len(&self) -> usize {
        self.live_records()
            .filter(|record| record.clean != NONE)
            .map(|record| self.clean[record.clean as usize].byte_len())
            .sum()
    }

    /// Bytes the dirty overlay holds for live edits: slots, the rows of dirty
    /// blocks, the blocks that hold one edit, and revision lists. Counted
    /// from lengths so the figure is the same after a transfer.
    pub(super) fn dirty_byte_len(&self) -> usize {
        let blocks = self
            .dirty_blocks
            .iter()
            .filter(|block| !block.slots.is_empty())
            .map(|block| {
                std::mem::size_of::<DirtyBlock>()
                    + block.offsets.len() * std::mem::size_of::<u16>()
                    + block.slots.len() * std::mem::size_of::<u32>()
            })
            .sum::<usize>();
        let revisions = self
            .revisions
            .iter()
            .map(|list| {
                std::mem::size_of::<RevisionSlots>() + list.slots.len() * std::mem::size_of::<u32>()
            })
            .sum::<usize>();
        let singles = (self.single_blocks.len() - self.free_single_blocks.len())
            * std::mem::size_of::<SingleBlock>();

        blocks + singles + revisions + self.dirty_cells() * std::mem::size_of::<DirtySlot>()
    }

    pub(super) fn loaded_cells(&self) -> usize {
        let clean = self
            .live_records()
            .filter(|record| record.clean != NONE)
            .map(|record| {
                self.clean[record.clean as usize]
                    .loaded
                    .iter()
                    .map(|word| word.count_ones() as usize)
                    .sum::<usize>()
            })
            .sum::<usize>();
        let dirty_only = self
            .live_slots()
            .filter(|slot| {
                let (row, col) = self.slot_cell(slot);
                !self.clean_loaded(row, col)
            })
            .count();

        clean + dirty_only
    }

    pub(super) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let indexes = stats.owner_mut(PAGED_INDEXES);
        indexes.add_vec::<Self>(1, 1);
        self.pages.add_memory_stats(indexes);
        indexes.add_vec::<PageRecord>(self.records.len(), self.records.capacity());
        indexes.add_vec::<CleanPage>(self.clean.len(), self.clean.capacity());
        for list in [
            &self.free_records,
            &self.free_clean,
            &self.read_pins,
            &self.viewport_pins,
            &self.scratch,
        ] {
            indexes.add_vec::<u32>(list.len(), list.capacity());
        }

        for clean in &self.clean {
            stats
                .owner_mut(PAGED_KINDS)
                .add_vec::<u8>(clean.kind.len(), clean.kind.capacity());
            stats
                .owner_mut(PAGED_PAYLOADS)
                .add_vec::<u64>(clean.payload.len(), clean.payload.capacity());
            stats
                .owner_mut(PAGED_STYLES)
                .add_vec::<u32>(clean.style.len(), clean.style.capacity());
            stats
                .owner_mut(PAGED_LOADED_BITMAPS)
                .add_vec::<u64>(clean.loaded.len(), clean.loaded.capacity());
        }

        let dirty = stats.owner_mut(PAGED_DIRTY_BITMAPS);
        self.dirty.add_memory_stats(dirty);
        dirty.add_vec::<DirtyBlock>(self.dirty_blocks.len(), self.dirty_blocks.capacity());
        for block in &self.dirty_blocks {
            dirty.add_vec::<u16>(block.offsets.len(), block.offsets.capacity());
            dirty.add_vec::<u32>(block.slots.len(), block.slots.capacity());
        }
        dirty.add_vec::<DirtySlot>(self.dirty_cells(), self.slots.capacity());
        dirty.add_vec::<u32>(self.free_slots.len(), self.free_slots.capacity());
        dirty.add_vec::<u32>(
            self.free_dirty_blocks.len(),
            self.free_dirty_blocks.capacity(),
        );
        dirty.add_vec::<SingleBlock>(self.single_blocks.len(), self.single_blocks.capacity());
        dirty.add_vec::<u32>(
            self.free_single_blocks.len(),
            self.free_single_blocks.capacity(),
        );
        dirty.add_vec::<RevisionSlots>(self.revisions.len(), self.revisions.capacity());
        for list in &self.revisions {
            dirty.add_vec::<u32>(list.slots.len(), list.slots.capacity());
        }

        let formulas = stats.owner_mut(FORMULAS);
        self.calculated.add_memory_stats(formulas);
        formulas.add_vec::<CalculatedBlock>(
            self.calculated_blocks.len(),
            self.calculated_blocks.capacity(),
        );
        formulas.add_vec::<u32>(
            self.free_calculated_blocks.len(),
            self.free_calculated_blocks.capacity(),
        );
        for block in &self.calculated_blocks {
            formulas.add_vec::<u64>(block.values.len(), block.values.capacity());
        }
    }

    fn write_record_transfer(&self, out: &mut Writer) {
        out.usize(self.records.len());
        for record in &self.records {
            for value in [
                record.col,
                record.page,
                record.clean,
                record.prev,
                record.next,
                record.state as u32,
                u32::from(record.pins),
            ] {
                out.u32(value);
            }
            out.u64(record.last_access.get());
        }
        out.ints(&self.free_records);
    }

    /// Writes the clean pages. A free page is reset before reuse, so a
    /// transfer drops its rows: releasing memory then also returns the pages
    /// that evictions, row deletes and shrinking local sheets left free.
    fn write_clean_transfer(&self, out: &mut Writer) {
        let mut free = vec![false; self.clean.len()];
        for &id in &self.free_clean {
            free[id as usize] = true;
        }
        out.usize(self.clean.len());
        for (page, is_free) in self.clean.iter().zip(free) {
            let empty = CleanPage::default();
            let clean = if is_free { &empty } else { page };
            out.bytes(&clean.kind);
            out.words(&clean.payload);
            out.ints(&clean.style);
            out.words(&clean.loaded);
        }
        out.ints(&self.free_clean);
    }

    pub(super) fn write_transfer(&self, out: &mut Writer) {
        out.usize(self.chunk_rows);
        out.usize(self.byte_budget);
        out.usize(self.max_dirty_cells);

        self.pages.write_transfer(out);
        self.write_record_transfer(out);

        self.write_clean_transfer(out);

        self.dirty.write_transfer(out);
        out.usize(self.dirty_blocks.len());
        for block in &self.dirty_blocks {
            out.u32(block.col);
            out.u32(block.block);
            let offsets: Vec<u32> = block.offsets.iter().map(|&offset| offset.into()).collect();
            out.ints(&offsets);
            out.ints(&block.slots);
        }
        out.ints(&self.free_dirty_blocks);
        out.usize(self.single_blocks.len());
        for single in &self.single_blocks {
            out.u32(single.col);
            out.u32(single.block);
        }
        out.ints(&self.free_single_blocks);

        out.usize(self.slots.len());
        for slot in &self.slots {
            out.u64(slot.payload);
            out.u64(slot.revision);
            for value in [
                slot.style,
                slot.block,
                slot.revision_index,
                u32::from(slot.offset),
                u32::from(slot.kind),
            ] {
                out.u32(value);
            }
        }
        out.ints(&self.free_slots);

        out.usize(self.revisions.len());
        for list in &self.revisions {
            out.u64(list.revision);
            out.ints(&list.slots);
        }

        self.calculated.write_transfer(out);
        out.usize(self.calculated_blocks.len());
        for block in &self.calculated_blocks {
            out.u32(block.col);
            out.u32(block.block);
            out.u32(block.cells);
            out.words(&block.values);
        }
        out.ints(&self.free_calculated_blocks);

        out.ints(&self.read_pins);
        out.ints(&self.viewport_pins);
        out.u32(self.lru_head);
        out.u32(self.lru_tail);
        out.u64(self.clock.get());
        out.u64(self.eviction_candidate_checks);
        out.u64(self.evictions);
        out.u32(u32::from(self.local));
    }

    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let mut paged = Self::new(input.usize()?, input.usize()?, input.usize()?)?;
        paged.pages = Directory::read_transfer(input)?;
        paged.read_page_records(input)?;
        paged.read_clean_pages(input)?;
        paged.read_dirty_overlay(input)?;
        paged.read_calculated_blocks(input)?;

        paged.read_pins = input.ints()?;
        paged.viewport_pins = input.ints()?;
        paged.lru_head = input.u32()?;
        paged.lru_tail = input.u32()?;
        paged.clock.set(input.u64()?);
        paged.eviction_candidate_checks = input.u64()?;
        paged.evictions = input.u64()?;
        paged.local = match input.u32()? {
            0 => false,
            1 => true,
            _ => return Err("invalid transferred page storage mode".into()),
        };

        Ok(paged)
    }

    /// Reads the page records and their free list.
    #[cfg(any(target_arch = "wasm32", test))]
    fn read_page_records(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        for _ in 0..input.count()? {
            let mut fields = [0u32; 7];
            for field in &mut fields {
                *field = input.u32()?;
            }
            let [col, page, clean, prev, next, state, pins] = fields;
            self.records.push(PageRecord {
                col,
                page,
                clean,
                prev,
                next,
                last_access: Cell::new(input.u64()?),
                state: PageState::from_transfer(state).ok_or("invalid transferred page state")?,
                pins: u8::try_from(pins).map_err(|_| "invalid transferred page pins")?,
            });
        }
        self.free_records = input.ints()?;
        Ok(())
    }

    /// Reads the clean pages and their free list. Each page holds a whole
    /// chunk of rows, or none when it is free.
    #[cfg(any(target_arch = "wasm32", test))]
    fn read_clean_pages(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        let rows = self.chunk_rows;
        for _ in 0..input.count()? {
            let clean = CleanPage {
                kind: input.bytes()?,
                payload: input.words()?,
                style: input.ints()?,
                loaded: input.words()?,
            };
            let empty = clean.kind.is_empty()
                && clean.payload.is_empty()
                && clean.style.is_empty()
                && clean.loaded.is_empty();
            let full = clean.kind.len() == rows
                && clean.payload.len() == rows
                && clean.style.len() == rows
                && clean.loaded.len() == rows.div_ceil(BITS_PER_WORD);
            if !empty && !full {
                return Err("invalid transferred page chunk".into());
            }
            if !all_source_kinds(&clean.kind) {
                return Err(INVALID_SOURCE_KIND.into());
            }
            self.clean.push(clean);
        }
        self.free_clean = input.ints()?;
        let mut free = vec![false; self.clean.len()];
        for &id in &self.free_clean {
            *free
                .get_mut(id as usize)
                .ok_or("invalid transferred free page")? = true;
        }
        // Only a free page may arrive without its rows.
        if self
            .clean
            .iter()
            .zip(&free)
            .any(|(clean, &is_free)| clean.kind.is_empty() && !is_free)
        {
            return Err("invalid transferred page chunk".into());
        }
        Ok(())
    }

    /// Reads the dirty overlay: its directory, blocks, single-cell blocks,
    /// slots and revision lists, with their free lists.
    #[cfg(any(target_arch = "wasm32", test))]
    fn read_dirty_overlay(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        self.dirty = Directory::read_transfer(input)?;
        for _ in 0..input.count()? {
            let mut block = DirtyBlock::new(input.u32()?, input.u32()?);
            block.offsets = input
                .ints()?
                .into_iter()
                .map(|offset| u16::try_from(offset).map_err(|_| "invalid transferred dirty row"))
                .collect::<Result<_, _>>()?;
            block.slots = input.ints()?;

            if block.offsets.len() != block.slots.len() {
                return Err("invalid transferred dirty block".into());
            }

            block.rebuild_bands();
            self.dirty_blocks.push(block);
        }
        self.free_dirty_blocks = input.ints()?;
        for _ in 0..input.count()? {
            self.single_blocks.push(SingleBlock {
                col: input.u32()?,
                block: input.u32()?,
            });
        }
        self.free_single_blocks = input.ints()?;

        for _ in 0..input.count()? {
            let payload = input.u64()?;
            let revision = input.u64()?;
            let mut fields = [0u32; 5];
            for field in &mut fields {
                *field = input.u32()?;
            }
            let [style, block, revision_index, offset, kind] = fields;
            self.slots.push(DirtySlot {
                payload,
                revision,
                style,
                block,
                revision_index,
                offset: u16::try_from(offset).map_err(|_| "invalid transferred dirty row")?,
                kind: source_kind(kind).ok_or(INVALID_SOURCE_KIND)?,
            });
        }
        self.free_slots = input.ints()?;

        for _ in 0..input.count()? {
            self.revisions.push(RevisionSlots {
                revision: input.u64()?,
                slots: input.ints()?,
            });
        }
        Ok(())
    }

    /// Reads the calculated-value overlay: its directory and blocks, with
    /// their free list.
    #[cfg(any(target_arch = "wasm32", test))]
    fn read_calculated_blocks(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        self.calculated = Directory::read_transfer(input)?;
        for _ in 0..input.count()? {
            let block = CalculatedBlock {
                col: input.u32()?,
                block: input.u32()?,
                cells: input.u32()?,
                values: input.words()?,
            };
            let is_live = block.col != FREE_ENTRY;
            if is_live && block.values.len() != self.calculated_rows() {
                return Err("invalid transferred calculated block".into());
            }
            self.calculated_blocks.push(block);
        }
        self.free_calculated_blocks = input.ints()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Directory, DirtyBlock, DirtyRowWrite, DirtySlot, PagedStorage, SourceCell,
        DIRTY_BLOCK_ROWS, NONE,
    };
    use crate::tests::support::xorshift as next_random;
    use crate::transfer::{Reader, Writer};
    use crate::types::{KIND_EMPTY, KIND_FORMULA, KIND_NUMBER, KIND_STRING};

    const ROWS: usize = 4;
    const TRANSFER_TAG: u32 = 1;

    fn budget_for(pages: usize) -> usize {
        PagedStorage::new(ROWS, 0, 0).unwrap().chunk_bytes() * pages
    }

    fn load(storage: &mut PagedStorage, page: usize, col: usize, payload: u64) {
        assert!(storage.hydrate(page * ROWS, col, SourceCell::new(KIND_NUMBER, payload, 0)));
    }

    fn is_resident(storage: &PagedStorage, page: usize, col: usize) -> bool {
        storage.clean_loaded(page * ROWS, col)
    }

    #[test]
    fn directory_frees_a_leaf_when_its_last_block_clears_and_reuses_it() {
        let mut directory = Directory::default();
        directory.set(2, 1000, 7);
        directory.set(2, 1001, 8);
        assert_eq!(directory.get(2, 1000), 7);
        assert_eq!(directory.get(2, 999), NONE);
        assert_eq!(directory.get(1, 1000), NONE);

        directory.clear(2, 1000);
        assert_eq!(directory.get(2, 1001), 8);
        directory.clear(2, 1001);
        assert_eq!(directory.get(2, 1001), NONE);
        assert_eq!(directory.free_leaves, vec![0]);

        directory.set(0, 5, 9);
        assert_eq!(directory.get(0, 5), 9);
        assert_eq!(directory.leaf_ids, vec![1]);
        assert!(directory.free_leaves.is_empty());
    }

    #[test]
    fn dirty_rows_find_slots_written_out_of_order_and_keep_shared_bands() {
        // A band covers 64 rows: 2 and 3 share one, 70 and 71 another.
        let mut storage = PagedStorage::new(DIRTY_BLOCK_ROWS * 2, 0, 16).unwrap();
        let order = [
            DIRTY_BLOCK_ROWS + 5,
            0,
            64,
            3,
            2,
            70,
            71,
            DIRTY_BLOCK_ROWS - 1,
        ];
        let revision_of = |index: usize| 1 + index as u64 % 2;

        for (index, &row) in order.iter().enumerate() {
            let payload = row as u64;
            let number = SourceCell::new(KIND_NUMBER, payload, 0);
            assert!(storage.write(row, 0, number, Some(revision_of(index))));
        }

        for &row in &order {
            assert_eq!(
                storage.read(row, 0),
                (KIND_NUMBER, row as u64, 0, true, true)
            );
        }

        assert_eq!(storage.read(1, 0), (KIND_EMPTY, 0, 0, false, false));
        assert!(storage.mark_clean(2, 0));
        assert_eq!(storage.read(3, 0), (KIND_NUMBER, 3, 0, true, true));
        assert!(storage.mark_clean(71, 0));
        assert_eq!(storage.read(70, 0), (KIND_NUMBER, 70, 0, true, true));

        storage.acknowledge_revision(1);
        for (index, &row) in order.iter().enumerate() {
            let dirty = revision_of(index) == 2 && row != 2 && row != 71;
            assert_eq!(
                storage.read(row, 0),
                (KIND_NUMBER, row as u64, 0, true, dirty)
            );
        }

        storage.acknowledge_revision(2);
        assert_eq!(storage.dirty_cells(), 0);
        assert_eq!(storage.dirty_byte_len(), 0);
        assert_eq!(storage.dirty_coordinates(), Vec::<f64>::new());
    }

    #[test]
    fn dirty_cells_and_calculated_blocks_survive_eviction_and_release_when_empty() {
        let mut storage = PagedStorage::new(ROWS, budget_for(1), 4).unwrap();
        assert!(storage.write(1, 0, SourceCell::new(KIND_NUMBER, 9, 0), Some(4)));
        assert!(storage.write(1, 0, SourceCell::new(KIND_NUMBER, 10, 0), Some(5)));
        load(&mut storage, 0, 0, 1);
        assert!(
            !storage.hydrate(1, 0, SourceCell::new(KIND_NUMBER, 30, 0)),
            "a page load keeps the local edit"
        );
        assert!(storage.set_calculated(2, 0, KIND_NUMBER, 20));
        load(&mut storage, 1, 0, 2);

        assert!(!is_resident(&storage, 0, 0));
        assert_eq!(storage.read(1, 0), (KIND_NUMBER, 10, 0, true, true));
        assert_eq!(storage.calculated_at(2, 0), Some((KIND_NUMBER, 20)));

        storage.remove_calculated(2, 0);
        assert!(!storage.has_calculated());
        storage.acknowledge_revision(4);
        assert_eq!(
            storage.read(1, 0),
            (KIND_NUMBER, 10, 0, true, true),
            "revision 5 owns the cell"
        );
        storage.acknowledge_revision(5);
        assert_eq!(storage.read(1, 0), (KIND_NUMBER, 10, 0, true, false));
        assert_eq!(storage.read(0, 0), (KIND_EMPTY, 0, 0, false, false));
        assert_eq!(storage.dirty_byte_len(), 0);
    }

    /// An edit far from every other one has its block to itself. That block
    /// holds no row lists, so the edit costs less than a slot and a dirty
    /// block of its own.
    #[test]
    fn isolated_edits_cost_less_than_a_dirty_block_each() {
        const EDITS: usize = 100;
        let mut storage = PagedStorage::new(ROWS, 0, EDITS).unwrap();
        for edit in 0..EDITS {
            let row = edit * 2 * DIRTY_BLOCK_ROWS;
            let number = SourceCell::new(KIND_NUMBER, edit as u64, 0);
            assert!(storage.write(row, edit % 2, number, Some(1)));
        }

        let block_each =
            EDITS * (std::mem::size_of::<DirtyBlock>() + std::mem::size_of::<DirtySlot>());
        assert!(storage.dirty_byte_len() < block_each);
    }

    #[test]
    fn dirty_overlay_limit_fails_closed_without_changing_existing_cells() {
        let mut storage = PagedStorage::new(ROWS, 0, 2).unwrap();
        assert!(storage.write(0, 0, SourceCell::new(KIND_EMPTY, 1, 0), Some(1)));
        assert!(storage.write(4, 0, SourceCell::new(KIND_EMPTY, 2, 0), Some(1)));
        assert!(!storage.write(8, 0, SourceCell::new(KIND_EMPTY, 3, 0), Some(1)));
        assert_eq!(storage.dirty_cells(), 2);
        assert_eq!(storage.read(8, 0), (KIND_EMPTY, 0, 0, false, false));
        assert!(storage.write(0, 0, SourceCell::new(KIND_EMPTY, 4, 0), Some(2)));
        assert_eq!(storage.read(0, 0), (KIND_EMPTY, 4, 0, true, true));
    }

    #[test]
    fn transfer_keeps_dirty_slots_and_calculated_blocks() {
        let mut storage = PagedStorage::new(ROWS, budget_for(2), 4).unwrap();
        load(&mut storage, 0, 0, 1);
        load(&mut storage, 1, 0, 2);
        assert!(storage.write(5, 1, SourceCell::new(KIND_NUMBER, 30, 7), Some(9)));
        assert!(storage.set_calculated(3, 1, KIND_NUMBER, 40));

        let mut restored = transferred(&storage);

        assert_eq!(restored.read(5, 1), (KIND_NUMBER, 30, 7, true, true));
        assert_eq!(restored.calculated_at(3, 1), Some((KIND_NUMBER, 40)));
        assert_eq!(restored.dirty_coordinates(), vec![5.0, 1.0]);
        assert_eq!(restored.dirty_byte_len(), storage.dirty_byte_len());

        restored.acknowledge_revision(9);
        assert_eq!(restored.dirty_cells(), 0);
    }

    fn transfer(storage: &PagedStorage) -> Vec<u8> {
        let mut out = Writer::new(TRANSFER_TAG);
        storage.write_transfer(&mut out);
        out.0
    }

    fn read_transfer(bytes: &[u8]) -> Result<PagedStorage, String> {
        let mut input = Reader::new(bytes, TRANSFER_TAG).unwrap();
        PagedStorage::read_transfer(&mut input)
    }

    /// A transfer of one dirty cell with `raw` in place of its 32-bit kind.
    fn transfer_with_dirty_kind(raw: u32) -> Vec<u8> {
        let mut storage = PagedStorage::new(ROWS, budget_for(1), 1).unwrap();
        assert!(storage.write(1, 0, SourceCell::new(KIND_NUMBER, 30, 0), Some(1)));
        let number = transfer(&storage);
        storage.slots[0].kind = KIND_STRING;
        let string = transfer(&storage);

        let kind_offset = number
            .iter()
            .zip(&string)
            .position(|(left, right)| left != right)
            .unwrap();
        let mut bytes = number;
        bytes[kind_offset..kind_offset + 4].copy_from_slice(&raw.to_le_bytes());
        bytes
    }

    #[test]
    fn transfer_refuses_dirty_and_clean_page_kinds_the_store_cannot_hold() {
        assert!(read_transfer(&transfer_with_dirty_kind(KIND_FORMULA.into())).is_ok());

        let mut clean_page = PagedStorage::new(ROWS, budget_for(1), 1).unwrap();
        load(&mut clean_page, 0, 0, 1);
        clean_page.clean[0].kind[0] = KIND_FORMULA + 1;
        for bytes in [
            transfer_with_dirty_kind(5),
            transfer_with_dirty_kind(0x105),
            transfer(&clean_page),
        ] {
            let error = read_transfer(&bytes).err();
            assert_eq!(error.as_deref(), Some("invalid transferred source kind"));
        }
    }

    /// One page of the eviction model.
    #[derive(Clone, Copy, Default)]
    struct ModelPage {
        resident: bool,
        access: u64,
        read_pinned: bool,
        viewport_pinned: bool,
    }

    impl ModelPage {
        const fn is_evictable(self) -> bool {
            self.resident && !self.read_pinned && !self.viewport_pinned
        }
    }

    /// A reference model of the eviction order without access stamps: every
    /// access moves the page to the newest place, and eviction takes the
    /// oldest unpinned page.
    struct EvictionModel {
        /// Pages by column, then page.
        columns: Vec<Vec<ModelPage>>,
        clock: u64,
        resident_limit: usize,
    }

    impl EvictionModel {
        fn access(&mut self) -> u64 {
            self.clock += 1;
            self.clock
        }

        fn pages(&mut self) -> impl Iterator<Item = (usize, usize, &mut ModelPage)> {
            self.columns
                .iter_mut()
                .enumerate()
                .flat_map(|(col, pages)| {
                    pages
                        .iter_mut()
                        .enumerate()
                        .map(move |(page, state)| (col, page, state))
                })
        }

        fn load(&mut self, page: usize, col: usize) {
            if self.columns[col][page].resident {
                self.read(page, col);
                return;
            }

            // Evicts until the new page fits or no unpinned page is left.
            while self
                .columns
                .iter()
                .flatten()
                .filter(|page| page.resident)
                .count()
                >= self.resident_limit
            {
                let oldest = self
                    .pages()
                    .filter(|(_, _, page)| page.is_evictable())
                    .min_by_key(|&(col, page, ref state)| (state.access, col, page))
                    .map(|(col, page, _)| (col, page));
                let Some((col, page)) = oldest else {
                    break;
                };
                self.columns[col][page].resident = false;
            }

            let access = self.access();
            let loaded = &mut self.columns[col][page];
            loaded.resident = true;
            loaded.access = access;
        }

        fn read(&mut self, page: usize, col: usize) {
            let access = self.access();
            let read = &mut self.columns[col][page];
            if read.resident {
                read.access = access;
            }
        }

        /// Read pins replace the previous ones and share one access.
        fn pin_read_window(&mut self, col: usize, pages: std::ops::Range<usize>) {
            let access = self.access();
            for (pinned_col, page, state) in self.pages() {
                state.read_pinned = pinned_col == col && pages.contains(&page);
                if state.read_pinned && state.resident {
                    state.access = access;
                }
            }
        }

        fn pin_viewport(&mut self, col: usize, pages: std::ops::Range<usize>) {
            for (pinned_col, page, state) in self.pages() {
                state.viewport_pinned = pinned_col == col && pages.contains(&page);
            }
        }
    }

    fn transferred(storage: &PagedStorage) -> PagedStorage {
        let mut out = Writer::new(TRANSFER_TAG);
        storage.write_transfer(&mut out);
        let mut input = Reader::new(&out.0, TRANSFER_TAG).unwrap();
        let restored = PagedStorage::read_transfer(&mut input).unwrap();
        input.finish().unwrap();
        restored
    }

    /// Random loads, reads, pins and transfers on 400 paged sheets keep the
    /// resident pages of the eviction model above after every operation.
    #[test]
    fn access_stamps_evict_the_pages_the_moved_list_evicted() {
        const SHEETS: u32 = 400;
        const STEPS: usize = 200;
        const COLS: usize = 3;
        const PAGES: usize = 12;

        for sheet in 0..SHEETS {
            let mut seed = 0x9e37_79b9 ^ (sheet + 1).wrapping_mul(0x85eb_ca6b);
            let resident_limit = 1 + next_random(&mut seed, 6);
            let mut storage = PagedStorage::new(ROWS, budget_for(resident_limit), 0).unwrap();
            let mut model = EvictionModel {
                columns: vec![vec![ModelPage::default(); PAGES]; COLS],
                clock: 0,
                resident_limit,
            };

            for step in 0..STEPS {
                let col = next_random(&mut seed, COLS);
                let page = next_random(&mut seed, PAGES);
                let pages = page..(page + next_random(&mut seed, 3)).min(PAGES);
                match next_random(&mut seed, 10) {
                    0..=3 => {
                        load(&mut storage, page, col, step as u64);
                        model.load(page, col);
                    }
                    4..=6 => {
                        storage.read(page * ROWS + next_random(&mut seed, ROWS), col);
                        model.read(page, col);
                    }
                    7 => {
                        let rows = pages.start * ROWS..pages.end * ROWS;
                        storage.pin_read_window(rows.start, rows.end, &[], &[col as u32]);
                        model.pin_read_window(col, pages);
                    }
                    8 => {
                        let [first, end] =
                            [pages.start, pages.end].map(|page| (page * ROWS) as u32);
                        storage.pin_viewport_bands(&[first, end, col as u32, col as u32 + 1]);
                        model.pin_viewport(col, pages);
                    }
                    _ => storage = transferred(&storage),
                }

                for (col, page, state) in model.pages() {
                    assert_eq!(
                        is_resident(&storage, page, col),
                        state.resident,
                        "sheet {sheet}, step {step}, page {page}, col {col}"
                    );
                }
            }
        }
    }

    /// What [`PagedStorage::write_column`] does for one cell, through the
    /// single-cell writes.
    fn write_one_cell(
        storage: &mut PagedStorage,
        col: usize,
        (row, kind, payload, style): (usize, u8, u64, u32),
        dirty: DirtyRowWrite,
    ) {
        if dirty == DirtyRowWrite::Update {
            storage.remove_calculated(row, col);
            assert!(
                storage.write(row, col, SourceCell::new(kind, payload, style), None),
                "an unrevisioned write is accepted"
            );
        } else if storage.hydrate(row, col, SourceCell::new(kind, payload, style)) {
            storage.remove_calculated(row, col);
        }
    }

    fn assert_same_cells(actual: &PagedStorage, expected: &PagedStorage, rows: usize) {
        for (row, col) in (0..2).flat_map(|col| (0..rows).map(move |row| (row, col))) {
            assert_eq!(actual.read(row, col), expected.read(row, col));
            assert_eq!(
                actual.calculated_at(row, col),
                expected.calculated_at(row, col)
            );
        }
        assert_eq!(actual.dirty_coordinates(), expected.dirty_coordinates());
    }

    /// Column writes of 400 random page loads leave the cells, dirty edits and
    /// resident pages that one cell write at a time leaves.
    #[test]
    fn column_writes_match_cell_writes() {
        const SHEETS: u32 = 400;
        const PAGES: usize = 16;

        for sheet in 0..SHEETS {
            let mut seed = 0x2545_f491 ^ (sheet + 1).wrapping_mul(0x9e37_79b9);
            let mut random = |bound: usize| next_random(&mut seed, bound);
            let budget = budget_for(1 + random(PAGES));
            let mut cells = PagedStorage::new(ROWS, budget, 64).unwrap();
            let mut columns = PagedStorage::new(ROWS, budget, 64).unwrap();
            for _ in 0..random(12) {
                let (row, col) = (random(PAGES * ROWS), random(2));
                let payload = random(100) as u64;
                let calculated_row = random(PAGES * ROWS);
                for storage in [&mut cells, &mut columns] {
                    let number = SourceCell::new(KIND_NUMBER, payload, 1);
                    assert!(storage.write(row, col, number, Some(7)));
                    assert!(storage.set_calculated(calculated_row, col, KIND_NUMBER, 3));
                }
            }

            for load in 0..8 {
                let col = random(2);
                let start = random(PAGES * ROWS);
                let len = 1 + random(3 * ROWS);
                let dirty = if random(2) == 0 {
                    DirtyRowWrite::Keep
                } else {
                    DirtyRowWrite::Update
                };
                let rows: Vec<usize> = if random(4) == 0 {
                    (start..start + len).rev().collect()
                } else {
                    (start..start + len).collect()
                };
                let value = |row: usize| (row, KIND_NUMBER, (load * 1000 + row) as u64, 2);

                for &row in &rows {
                    write_one_cell(&mut cells, col, value(row), dirty);
                }
                columns.write_column(col, rows.len(), &|index| value(rows[index]), dirty);

                for (col, page) in
                    (0..2).flat_map(|col| (0..PAGES + 4).map(move |page| (col, page)))
                {
                    assert_eq!(
                        is_resident(&columns, page, col),
                        is_resident(&cells, page, col),
                        "sheet {sheet}, load {load}, page {page}, col {col}"
                    );
                }
            }

            assert_same_cells(&columns, &cells, (PAGES + 4) * ROWS);
        }
    }
}
