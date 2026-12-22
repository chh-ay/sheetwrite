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

mod columns;
mod directory;
mod rows;
mod transfer;

use super::{DirtyRowWrite, SourceCell, MAX_PAGE_CHUNK_ROWS};
use crate::convert::u32_from_usize;
use crate::derived::{decode_cell, encode_cell, ABSENT_TAG};
use crate::graph::DirtyRect;
use crate::memory::{
    StoreMemoryStats, FORMULAS, PAGED_DIRTY_BITMAPS, PAGED_INDEXES, PAGED_KINDS,
    PAGED_LOADED_BITMAPS, PAGED_PAYLOADS, PAGED_STYLES,
};
use crate::slab_id::{allocate, sort_dedup, SlabId};
use crate::types::{CellKey, KIND_EMPTY};
use directory::Directory;

pub(super) const BITS_PER_WORD: usize = 64;

/// An absent page, block, slab entry or list link.
const NONE: u32 = u32::MAX;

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

/// What the dirty directory names for one block.
#[derive(Clone, Copy)]
enum DirtyEntry {
    None,
    /// The block holds one edit: the edit's slot.
    Single(SlabId<DirtySlot>),
    Rows(SlabId<DirtyBlock>),
}

impl DirtyEntry {
    #[inline]
    const fn from_raw(raw: u32) -> Self {
        if raw == NONE {
            Self::None
        } else if raw & SINGLE == 0 {
            Self::Rows(SlabId::from_raw(raw))
        } else {
            Self::Single(SlabId::from_raw(raw & !SINGLE))
        }
    }
}

/// The dirty block a slot's edit is filed in.
#[derive(Clone, Copy)]
enum SlotBlock {
    Rows(SlabId<DirtyBlock>),
    Single(SlabId<SingleBlock>),
}

impl SlotBlock {
    #[inline]
    const fn from_raw(raw: u32) -> Self {
        if raw & SINGLE == 0 {
            Self::Rows(SlabId::from_raw(raw))
        } else {
            Self::Single(SlabId::from_raw(raw & !SINGLE))
        }
    }

    #[inline]
    const fn raw(self) -> u32 {
        match self {
            Self::Rows(id) => id.raw(),
            Self::Single(id) => SINGLE | id.raw(),
        }
    }
}

/// log2 of the most rows a calculated block holds: 8 KiB of results.
const MAX_CALCULATED_BLOCK_SHIFT: u32 = 10;

#[inline]
pub(super) const fn bit(bits: &[u64], offset: usize) -> bool {
    bits[offset.div_euclid(BITS_PER_WORD)] & (1 << (offset % BITS_PER_WORD)) != 0
}

/// Whether the `len` bits from `start` are all set, a word at a time.
pub(super) fn all_bits(bits: &[u64], start: usize, length: usize) -> bool {
    let mut offset = start;
    let end = start + length;
    while offset < end {
        let shift = offset % BITS_PER_WORD;
        let take = (BITS_PER_WORD - shift).min(end - offset);
        let mask = (u64::MAX >> (BITS_PER_WORD - take)) << shift;
        if bits[offset.div_euclid(BITS_PER_WORD)] & mask != mask {
            return false;
        }
        offset += take;
    }
    true
}

#[inline]
const fn set_bit(bits: &mut [u64], offset: usize) {
    bits[offset.div_euclid(BITS_PER_WORD)] |= 1 << (offset % BITS_PER_WORD);
}

#[inline]
const fn clear_bit(bits: &mut [u64], offset: usize) {
    bits[offset.div_euclid(BITS_PER_WORD)] &= !(1 << (offset % BITS_PER_WORD));
}

/// One source cell of paged storage as a read finds it: its scalar and
/// style, whether its page holds it, and whether an edit does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PagedCell {
    pub(super) kind: u8,
    pub(super) payload: u64,
    pub(super) style: u32,
    pub(super) loaded: bool,
    pub(super) dirty: bool,
}

impl PagedCell {
    /// An empty cell, loaded when the sheet is local.
    const fn empty(loaded: bool) -> Self {
        Self {
            kind: KIND_EMPTY,
            payload: 0,
            style: 0,
            loaded,
            dirty: false,
        }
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
            + self.payload.len() * size_of::<u64>()
            + self.style.len() * size_of::<u32>()
            + self.loaded.len() * size_of::<u64>()
    }
}

/// What a page record holds. A record without a clean page lives only for its
/// pins; one with neither is freed.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum PageState {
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
pub(super) struct PageRecord {
    column: u32,
    page: u32,
    clean: SlabId<CleanPage>,
    previous: SlabId<Self>,
    next: SlabId<Self>,
    /// The access stamp: the clock value of the last access, shifted left
    /// once, and [`QUEUED`]. Reads move it through `&self`; the eviction list
    /// changes only under `&mut self`.
    last_access: Cell<u64>,
    state: PageState,
    pins: u8,
}

// There is one record per page of a paged sheet, so its size matters. The
// queued bit lives in the access stamp, so the record needs no second stamp.
assert_size!(PageRecord, 32);

impl PageRecord {
    /// A new record starts as [`PageState::Pinned`] with no pins: its caller
    /// attaches a clean page or a pin before anything can free it.
    const fn new(column: u32, page: u32) -> Self {
        Self {
            column,
            page,
            clean: SlabId::NONE,
            previous: SlabId::NONE,
            next: SlabId::NONE,
            last_access: Cell::new(0),
            state: PageState::Pinned,
            pins: 0,
        }
    }

    #[inline]
    fn is_evictable(&self) -> bool {
        self.state == PageState::Resident && self.pins == 0
    }

    #[inline]
    const fn access(&self) -> u64 {
        self.last_access.get() >> 1
    }

    /// Eviction order: oldest access first, then directory position.
    #[inline]
    const fn eviction_key(&self) -> (u64, u32, u32) {
        (self.access(), self.column, self.page)
    }
}

/// The unacknowledged edits of one dirty block: the dirty row offsets in
/// order, their slot ids, and one dirty bit per band of rows. A clear band bit
/// answers a clean read without searching; a dirty read binary-searches the
/// offsets.
pub(crate) struct DirtyBlock {
    bands: u64,
    column: u32,
    block: u32,
    offsets: Vec<u16>,
    slots: Vec<SlabId<DirtySlot>>,
}

impl DirtyBlock {
    const fn new(column: u32, block: u32) -> Self {
        Self {
            bands: 0,
            column,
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
    fn slot(&self, offset: usize) -> Option<SlabId<DirtySlot>> {
        if self.bands & Self::band_bit(offset) == 0 {
            return None;
        }

        self.position(offset).ok().map(|at| self.slots[at])
    }

    #[inline(always)]
    fn insert(&mut self, offset: usize, slot: SlabId<DirtySlot>) {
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
    fn retain(&mut self, mut keep: impl FnMut(SlabId<DirtySlot>) -> bool) {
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
    column: u32,
    block: u32,
}

// One per isolated unacknowledged edit of a paged sheet.
assert_size!(SingleBlock, 8);

const FREE_SINGLE_BLOCK: SingleBlock = SingleBlock {
    column: FREE_ENTRY,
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

impl DirtySlot {
    #[inline]
    const fn block(&self) -> SlotBlock {
        SlotBlock::from_raw(self.block)
    }

    /// The [`SingleBlock`] of an edit that is its block's only one.
    #[inline]
    const fn single_block(&self) -> SlabId<SingleBlock> {
        SlabId::from_raw(self.block & !SINGLE)
    }
}

// One per unacknowledged edit of a paged sheet.
const _: () = assert!(
    size_of::<DirtySlot>() == 32,
    "DirtySlot changed size: measure, then update this number"
);

/// A dirty block with row lists and the slot array it indexes.
#[derive(Clone, Copy)]
pub(crate) struct DirtyView<'a> {
    block: &'a DirtyBlock,
    slots: &'a [DirtySlot],
}

impl<'a> DirtyView<'a> {
    #[inline]
    pub(super) fn get(&self, offset: usize) -> Option<&'a DirtySlot> {
        let slots = self.slots;
        self.block.slot(offset).map(|id| &slots[id])
    }
}

/// Paged formula results of one calculated block. [`ABSENT_TAG`] marks a row
/// without one.
struct CalculatedBlock {
    column: u32,
    block: u32,
    cells: u32,
    values: Vec<u64>,
}

/// The slot ids one revision owns, in write order.
struct RevisionSlots {
    revision: u64,
    slots: Vec<SlabId<DirtySlot>>,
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
    free_records: Vec<SlabId<PageRecord>>,
    clean: Vec<CleanPage>,
    free_clean: Vec<SlabId<CleanPage>>,
    dirty: Directory,
    dirty_blocks: Vec<DirtyBlock>,
    free_dirty_blocks: Vec<SlabId<DirtyBlock>>,
    single_blocks: Vec<SingleBlock>,
    free_single_blocks: Vec<SlabId<SingleBlock>>,
    slots: Vec<DirtySlot>,
    free_slots: Vec<SlabId<DirtySlot>>,
    /// Sorted by revision.
    revisions: Vec<RevisionSlots>,
    calculated: Directory,
    calculated_blocks: Vec<CalculatedBlock>,
    free_calculated_blocks: Vec<SlabId<CalculatedBlock>>,
    /// Sorted, deduplicated record ids.
    read_pins: Vec<SlabId<PageRecord>>,
    /// Sorted, deduplicated record ids.
    viewport_pins: Vec<SlabId<PageRecord>>,
    /// Pin replacement scratch, empty between calls. An acknowledgement
    /// lists its touched blocks in its allocation.
    scratch: Vec<SlabId<PageRecord>>,
    /// The eviction list: evictable pages in order of the access each was
    /// queued at. A queued access is a lower bound of the page's own, so the
    /// first page whose stamp still has [`QUEUED`] is the least recent one.
    lru_head: SlabId<PageRecord>,
    lru_tail: SlabId<PageRecord>,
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
            lru_head: SlabId::NONE,
            lru_tail: SlabId::NONE,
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

    #[inline]
    pub(super) const fn split(&self, row: usize) -> (usize, usize) {
        (row >> self.page_shift, row & (self.chunk_rows - 1))
    }

    #[inline]
    pub(super) fn page_id(&self, column: usize, page: usize) -> SlabId<PageRecord> {
        SlabId::from_raw(self.pages.get(column, page))
    }

    #[inline]
    fn clean_page(&self, row: usize, column: usize) -> (Option<&CleanPage>, usize) {
        let (page, offset) = self.split(row);
        let id = self.page_id(column, page);
        if id.is_none() {
            return (None, offset);
        }

        let clean = self.records[id].clean;
        (clean.is_some().then(|| &self.clean[clean]), offset)
    }

    #[inline(always)]
    fn record_or_insert(&mut self, column: usize, page: usize) -> SlabId<PageRecord> {
        let existing = self.page_id(column, page);
        if existing.is_some() {
            return existing;
        }

        let record = PageRecord::new(column as u32, page as u32);
        let id = allocate(&mut self.records, &mut self.free_records, record);
        self.pages.set(column, page, id.raw());
        id
    }

    /// Frees a record that holds no clean page and no pins.
    fn release_if_empty(&mut self, id: SlabId<PageRecord>) {
        let record = &mut self.records[id];
        if record.state == PageState::Resident || record.pins != 0 {
            return;
        }

        self.pages
            .clear(record.column as usize, record.page as usize);
        record.state = PageState::Free;
        self.free_records.push(id);
    }

    /// Returns a resident record's clean page to the free list. The record
    /// stays for its pins or is freed. The caller has unlinked it.
    #[inline(always)]
    fn drop_clean(&mut self, id: SlabId<PageRecord>) {
        let record = &mut self.records[id];
        self.free_clean.push(record.clean);
        record.clean = SlabId::NONE;
        record.state = PageState::Pinned;
        self.release_if_empty(id);
    }

    /// Attaches a clean page to a record at a new access. The access is the
    /// newest, so an evictable page goes last on the eviction list.
    #[inline(always)]
    fn attach_clean(&mut self, id: SlabId<PageRecord>, clean: SlabId<CleanPage>) {
        let access = self.next_access();
        let record = &mut self.records[id];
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

    fn slot_cell(&self, slot: &DirtySlot) -> (usize, usize) {
        let (column, block) = match slot.block() {
            SlotBlock::Rows(id) => {
                let block = &self.dirty_blocks[id];
                (block.column, block.block)
            }
            SlotBlock::Single(id) => {
                let single = self.single_blocks[id];
                (single.column, single.block)
            }
        };
        let row = ((block as usize) << DIRTY_BLOCK_SHIFT) + usize::from(slot.offset);
        (row, column as usize)
    }

    pub(super) const fn chunk_bytes(&self) -> usize {
        let words = self.chunk_rows.div_ceil(BITS_PER_WORD);
        self.chunk_rows * (size_of::<u8>() + size_of::<u64>() + size_of::<u32>())
            + words * size_of::<u64>()
    }

    fn next_access(&self) -> u64 {
        let next = self.clock.get().wrapping_add(1);
        self.clock.set(next);
        next
    }

    fn lru_unlink(&mut self, id: SlabId<PageRecord>) {
        let record = &mut self.records[id];
        let (previous, next) = (record.previous, record.next);
        record.previous = SlabId::NONE;
        record.next = SlabId::NONE;

        if previous.is_none() {
            self.lru_head = next;
        } else {
            self.records[previous].next = next;
        }

        if next.is_none() {
            self.lru_tail = previous;
        } else {
            self.records[next].previous = previous;
        }
    }

    /// Links `id` after `prev`, or at the head when `prev` is [`SlabId::NONE`].
    fn lru_link_after(&mut self, id: SlabId<PageRecord>, previous: SlabId<PageRecord>) {
        let next = if previous.is_none() {
            self.lru_head
        } else {
            self.records[previous].next
        };
        let record = &mut self.records[id];
        record.previous = previous;
        record.next = next;

        if previous.is_none() {
            self.lru_head = id;
        } else {
            self.records[previous].next = id;
        }

        if next.is_none() {
            self.lru_tail = id;
        } else {
            self.records[next].previous = id;
        }
    }

    /// Queues an evictable page at its current access. The walk from the tail
    /// compares current accesses: a page it passes was read after `id`'s
    /// access, and every page before the stop was queued no later than it.
    /// Recently read or unpinned pages sort last, so the walk is short.
    fn lru_queue(&mut self, id: SlabId<PageRecord>) {
        let record = &self.records[id];
        record.last_access.set(record.last_access.get() | QUEUED);
        let key = record.eviction_key();
        let mut previous = self.lru_tail;

        while previous.is_some() && self.records[previous].eviction_key() > key {
            previous = self.records[previous].previous;
        }

        self.lru_link_after(id, previous);
    }

    /// Records an access to a resident page: a new stamp, unless the page
    /// already holds the newest one. The eviction list does not change; it
    /// finds the moved stamp when the page reaches its head.
    #[inline]
    pub(super) fn touch(&self, id: SlabId<PageRecord>) {
        if id.is_none() {
            return;
        }

        let record = &self.records[id];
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
            if candidate.is_none() {
                break;
            }

            self.eviction_candidate_checks = self.eviction_candidate_checks.saturating_add(1);
            self.lru_unlink(candidate);

            if self.records[candidate].last_access.get() & QUEUED == 0 {
                // Read since it was queued: it goes back at its new access.
                self.lru_queue(candidate);
                continue;
            }

            self.drop_clean(candidate);
            self.evictions = self.evictions.saturating_add(1);
        }
    }

    /// The clean page of (`column`, `page`), loading an empty one when absent.
    // Single-cell writes and column writes both load pages here. It is inlined
    // into each, for the reason given at `CleanPage::new`.
    #[inline(always)]
    fn ensure_clean(&mut self, column: usize, page: usize) -> &mut CleanPage {
        let id = self.record_or_insert(column, page);
        let existing = self.records[id].clean;

        if existing.is_some() {
            self.touch(id);
            return &mut self.clean[existing];
        }

        self.evict_for_chunk();

        let clean = if let Some(reused) = self.free_clean.pop() {
            self.clean[reused].restore(self.chunk_rows);
            self.clean[reused].reset();
            reused
        } else {
            let id = SlabId::next(&self.clean);
            self.clean.push(CleanPage::new(self.chunk_rows));
            id
        };
        self.attach_clean(id, clean);
        &mut self.clean[clean]
    }

    pub(super) fn clean_loaded(&self, row: usize, column: usize) -> bool {
        let (clean, offset) = self.clean_page(row, column);
        self.local || clean.is_some_and(|page| bit(&page.loaded, offset))
    }

    #[inline]
    fn dirty_entry(&self, row: usize, column: usize) -> DirtyEntry {
        DirtyEntry::from_raw(self.dirty.get(column, row >> DIRTY_BLOCK_SHIFT))
    }

    #[inline]
    fn dirty_slot(&self, row: usize, column: usize) -> Option<SlabId<DirtySlot>> {
        let offset = row & (DIRTY_BLOCK_ROWS - 1);
        match self.dirty_entry(row, column) {
            DirtyEntry::None => None,
            DirtyEntry::Single(slot) => {
                (usize::from(self.slots[slot].offset) == offset).then_some(slot)
            }
            DirtyEntry::Rows(block) => self.dirty_blocks[block].slot(offset),
        }
    }

    pub(super) fn is_dirty(&self, row: usize, column: usize) -> bool {
        self.dirty_slot(row, column).is_some()
    }

    /// One source cell and its residency. Out of line so the dense branches
    /// of the cell accessors stay small.
    #[inline(never)]
    pub(super) fn read(&self, row: usize, column: usize) -> PagedCell {
        if let Some(slot) = self.dirty_slot(row, column) {
            let cell = &self.slots[slot];
            return PagedCell {
                kind: cell.kind,
                payload: cell.payload,
                style: cell.style,
                loaded: true,
                dirty: true,
            };
        }

        let (page, offset) = self.split(row);
        let id = self.page_id(column, page);
        if id.is_none() {
            return PagedCell::empty(self.local);
        }

        let clean = self.records[id].clean;
        if clean.is_none() {
            return PagedCell::empty(self.local);
        }

        self.touch(id);
        let clean_page = &self.clean[clean];

        if !bit(&clean_page.loaded, offset) {
            return PagedCell::empty(self.local);
        }

        PagedCell {
            kind: clean_page.kind[offset],
            payload: clean_page.payload[offset],
            style: clean_page.style[offset],
            loaded: true,
            dirty: false,
        }
    }

    /// The clean page, dirty block and calculated block around (`row`, `column`).
    /// A run over it records one access to the clean page when `touch` is set.
    #[inline(never)]
    pub(super) fn run_view(&self, row: usize, column: usize, touch: bool) -> RunView<'_> {
        let (page, _) = self.split(row);
        let page_id = self.page_id(column, page);

        if touch {
            self.touch(page_id);
        }

        let clean = if page_id.is_none() {
            SlabId::NONE
        } else {
            self.records[page_id].clean
        };
        let dirty = self.dirty_entry(row, column);
        let (calculated_index, calculated_offset) = self.calculated_split(row);
        let calculated = self.calculated_id(column, calculated_index);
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
            calculated: if calculated.is_none() {
                &[]
            } else {
                &self.calculated_blocks[calculated].values
            },
            calculated_first_row,
            end_row,
        };
        if clean.is_some() {
            let page = &self.clean[clean];
            view.kinds = &page.kind;
            view.payloads = &page.payload;
            view.styles = &page.style;
            view.loaded = Some(&page.loaded);
        }

        match dirty {
            DirtyEntry::None => {}
            DirtyEntry::Single(slot) => {
                let edit = &self.slots[slot];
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
            DirtyEntry::Rows(block) => {
                view.dirty = Some(DirtyView {
                    block: &self.dirty_blocks[block],
                    slots: &self.slots,
                });
            }
        }

        view
    }

    fn write_clean(&mut self, row: usize, column: usize, source: SourceCell) {
        let (page, offset) = self.split(row);
        let clean = self.ensure_clean(column, page);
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
        column: usize,
        length: usize,
        cell: &ColumnCell<'_>,
        dirty: DirtyRowWrite,
    ) {
        // (page, clean page id) of the run being written.
        let mut current = None;

        for index in 0..length {
            let (row, kind, payload, style) = cell(index);
            let dirty_slot = self.dirty_slot(row, column);
            if let Some(slot) = dirty_slot.filter(|_| dirty == DirtyRowWrite::Update) {
                let cell = &mut self.slots[slot];
                cell.kind = kind;
                cell.payload = payload;
                cell.style = style;
                self.remove_calculated(row, column);
            }
            if dirty_slot.is_some() {
                continue;
            }

            let (page, offset) = self.split(row);
            let clean = match current {
                Some((current_page, clean)) if current_page == page => clean,
                _ => {
                    self.ensure_clean(column, page);
                    let clean = self.records[self.page_id(column, page)].clean;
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
                self.remove_calculated(row, column);
            }
        }
    }

    pub(super) const fn dirty_cells(&self) -> usize {
        self.slots.len() - self.free_slots.len()
    }

    pub(super) fn can_dirty_cell(&self, row: usize, column: usize) -> bool {
        self.local || self.is_dirty(row, column) || self.dirty_cells() < self.max_dirty_cells
    }

    pub(super) fn can_dirty_rect(&self, r0: usize, c0: usize, rows: usize, columns: usize) -> bool {
        if self.local {
            return true;
        }

        // The rectangle fits while its clean cells number at most the slots
        // left; the scan stops at the first one past them.
        let room = self.max_dirty_cells.saturating_sub(self.dirty_cells());
        (c0..c0 + columns)
            .flat_map(|column| (r0..r0 + rows).map(move |row| (row, column)))
            .filter(|&(row, column)| !self.is_dirty(row, column))
            .nth(room)
            .is_none()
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
        let columns = rect.col_start as usize..=rect.col_end as usize;
        let cells =
            (rows.end() - rows.start() + 1).saturating_mul(columns.end() - columns.start() + 1);
        let additional = columns
            .flat_map(|column| rows.clone().map(move |row| (row, column)))
            .filter(|&(row, column)| !self.is_dirty(row, column))
            .count();
        self.reserve_dirty(additional, cells, revision)
    }

    pub(super) fn prepare_dirty_cells(&mut self, cells: &[(usize, usize)], revision: u64) -> bool {
        if self.local {
            return true;
        }

        let additional = cells
            .iter()
            .filter(|&&(row, column)| !self.is_dirty(row, column))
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

    fn reserve_revision_slot(&mut self, revision: u64, slot: SlabId<DirtySlot>) -> Option<u32> {
        let list = self.revision_list(revision)?;
        let slots = &mut self.revisions[list].slots;
        slots.try_reserve(1).ok()?;
        let index = u32_from_usize(slots.len());
        slots.push(slot);
        Some(index)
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
            self.slots[moved].revision_index = index;
        }

        if slots.is_empty() {
            self.revisions.remove(list);
        }
    }

    /// Files `slot`, a new edit at (`row`, `column`), in its dirty block. A
    /// block's first edit goes in the directory alone; its second gives the
    /// block row lists.
    #[inline(always)]
    fn insert_dirty(&mut self, row: usize, column: usize, slot: SlabId<DirtySlot>) {
        let index = row >> DIRTY_BLOCK_SHIFT;
        let offset = row & (DIRTY_BLOCK_ROWS - 1);
        let block = match DirtyEntry::from_raw(self.dirty.get(column, index)) {
            DirtyEntry::None => {
                self.dirty.set(column, index, SINGLE | slot.raw());
                let single = SingleBlock {
                    column: column as u32,
                    block: index as u32,
                };
                SlotBlock::Single(allocate(
                    &mut self.single_blocks,
                    &mut self.free_single_blocks,
                    single,
                ))
            }
            DirtyEntry::Single(first) => SlotBlock::Rows(self.add_block_rows(first)),
            DirtyEntry::Rows(block) => SlotBlock::Rows(block),
        };

        let cell = &mut self.slots[slot];
        cell.block = block.raw();
        cell.offset = offset as u16;
        if let SlotBlock::Rows(rows) = block {
            self.dirty_blocks[rows].insert(offset, slot);
        }
    }

    /// Gives the block whose only edit is `first` row lists, before it takes
    /// a second edit, and returns its [`DirtyBlock`] id. Once per block, so
    /// out of line.
    #[cold]
    #[inline(never)]
    fn add_block_rows(&mut self, first: SlabId<DirtySlot>) -> SlabId<DirtyBlock> {
        let cell = self.slots[first];
        let SingleBlock {
            column,
            block: index,
        } = self.free_single_block(cell.single_block());
        let mut block = DirtyBlock::new(column, index);
        block.insert(usize::from(cell.offset), first);
        let id = allocate(&mut self.dirty_blocks, &mut self.free_dirty_blocks, block);
        self.dirty.set(column as usize, index as usize, id.raw());
        self.slots[first].block = SlotBlock::Rows(id).raw();
        id
    }

    /// Puts single block `id` on the free list and returns where it was.
    fn free_single_block(&mut self, id: SlabId<SingleBlock>) -> SingleBlock {
        self.free_single_blocks.push(id);
        std::mem::replace(&mut self.single_blocks[id], FREE_SINGLE_BLOCK)
    }

    /// Frees a dirty block that holds no edit. A single block is freed
    /// always: its caller has removed the only edit.
    fn release_dirty_block(&mut self, block: SlotBlock) {
        let id = match block {
            SlotBlock::Single(single) => {
                let freed = self.free_single_block(single);
                self.dirty
                    .clear(freed.column as usize, freed.block as usize);
                return;
            }
            SlotBlock::Rows(id) => id,
        };

        let block = &mut self.dirty_blocks[id];
        if !block.slots.is_empty() {
            return;
        }

        self.dirty
            .clear(block.column as usize, block.block as usize);
        *block = DirtyBlock::new(FREE_ENTRY, 0);
        self.free_dirty_blocks.push(id);
    }

    fn free_slot(&mut self, slot: SlabId<DirtySlot>) {
        self.slots[slot].revision = FREE_SLOT;
        self.free_slots.push(slot);
    }

    /// The revision list index of dirty `slot`, holding `cell`, once it is
    /// written under `revision`: its own index when the revision stays, else
    /// a new entry in `revision`'s list, its old entry removed. `None` when
    /// the list has no room.
    fn slot_revision_index(
        &mut self,
        slot: SlabId<DirtySlot>,
        cell: DirtySlot,
        revision: u64,
    ) -> Option<u32> {
        if cell.revision == revision {
            return Some(cell.revision_index);
        }
        let index = self.reserve_revision_slot(revision, slot)?;
        self.remove_revision_slot(cell.revision, cell.revision_index);
        Some(index)
    }

    fn write_dirty(
        &mut self,
        row: usize,
        column: usize,
        source: SourceCell,
        revision: u64,
    ) -> bool {
        let SourceCell {
            kind,
            payload,
            style,
        } = source;
        debug_assert_ne!(
            revision, FREE_SLOT,
            "a written cell needs a revision, not the free mark"
        );

        if let Some(slot) = self.dirty_slot(row, column) {
            let cell = self.slots[slot];

            let Some(revision_index) = self.slot_revision_index(slot, cell, revision) else {
                return false;
            };

            self.slots[slot] = DirtySlot {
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

        self.slots[slot].revision_index = revision_index;
        self.insert_dirty(row, column, slot);
        true
    }

    /// Writes a source cell: a revisioned write lands in the dirty overlay, an
    /// unrevisioned one updates a dirty cell in place or the clean page.
    #[inline(never)]
    pub(super) fn write(
        &mut self,
        row: usize,
        column: usize,
        source: SourceCell,
        dirty_revision: Option<u64>,
    ) -> bool {
        // A local sheet has no datasource to acknowledge an edit against.
        if let Some(revision) = dirty_revision.filter(|_| !self.local) {
            return self.write_dirty(row, column, source, revision);
        }

        if let Some(slot) = self.dirty_slot(row, column) {
            let cell = &mut self.slots[slot];
            cell.kind = source.kind;
            cell.payload = source.payload;
            cell.style = source.style;
        } else {
            self.write_clean(row, column, source);
        }

        true
    }

    #[inline(never)]
    pub(super) fn hydrate(&mut self, row: usize, column: usize, source: SourceCell) -> bool {
        if self.is_dirty(row, column) {
            return false;
        }

        self.write_clean(row, column, source);
        true
    }

    /// Removes the edit of a cell from the dirty overlay and returns it.
    fn take_dirty(&mut self, row: usize, column: usize) -> Option<DirtySlot> {
        let slot = self.dirty_slot(row, column)?;
        let cell = self.slots[slot];
        self.remove_revision_slot(cell.revision, cell.revision_index);
        if let SlotBlock::Rows(block) = cell.block() {
            self.dirty_blocks[block].remove(usize::from(cell.offset));
        }
        self.release_dirty_block(cell.block());
        self.free_slot(slot);
        Some(cell)
    }

    /// Drops what an edit or a page wrote to a cell, so that it reads as not loaded.
    pub(super) fn unload(&mut self, row: usize, column: usize) {
        self.take_dirty(row, column);
        let (page, offset) = self.split(row);
        let id = self.page_id(column, page);
        if id.is_none() {
            return;
        }
        let clean = self.records[id].clean;
        if clean.is_some() {
            clear_bit(&mut self.clean[clean].loaded, offset);
        }
    }

    pub(super) fn mark_clean(&mut self, row: usize, column: usize) -> bool {
        let Some(cell) = self.take_dirty(row, column) else {
            return false;
        };
        self.write_clean(
            row,
            column,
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
        // The touched blocks, as raw `SlotBlock`s that sort with the `u32`
        // sort's code, reuse the pin scratch's allocation: ids are `u32`s.
        let mut touched: Vec<u32> = std::mem::take(&mut self.scratch)
            .into_iter()
            .map(SlabId::raw)
            .collect();

        for &slot in &owned {
            touched.push(self.slots[slot].block);
            self.free_slot(slot);
        }

        touched.sort_unstable();
        touched.dedup();

        for &block in &touched {
            if let SlotBlock::Rows(rows) = SlotBlock::from_raw(block) {
                let slots = &self.slots;
                self.dirty_blocks[rows].retain(|slot| slots[slot].revision != FREE_SLOT);
            }
        }

        // Freed slots keep their values, and writing clean values allocates
        // no slot, so the owned slots still describe their cells here. Blocks
        // are released afterwards because the slots name them.
        for slot in owned {
            let cell = self.slots[slot];
            let (row, column) = self.slot_cell(&cell);
            self.write_clean(
                row,
                column,
                SourceCell::new(cell.kind, cell.payload, cell.style),
            );
        }

        for &block in &touched {
            self.release_dirty_block(SlotBlock::from_raw(block));
        }

        touched.clear();
        self.scratch = touched.into_iter().map(SlabId::from_raw).collect();
    }

    /// Appends the page record of (`column`, `page`) to `next`; replacing the
    /// pins removes duplicates. One out-of-line copy of the record lookup for
    /// the pin loops: inlined into each, `pinReadWindow` grew by 686 bytes.
    fn collect_pin(&mut self, column: usize, page: usize, next: &mut Vec<SlabId<PageRecord>>) {
        next.push(self.record_or_insert(column, page));
    }

    pub(super) fn pin_read_window(
        &mut self,
        start: usize,
        end: usize,
        rows: &[u32],
        columns: &[u32],
    ) {
        let mut next = std::mem::take(&mut self.scratch);

        // Column by column: the window's pages, or the listed rows' pages.
        if rows.is_empty() && start < end {
            let pages = start >> self.page_shift..=(end - 1) >> self.page_shift;
            let pins = columns
                .iter()
                .flat_map(|&column| pages.clone().map(move |page| (column as usize, page)));
            for (column, page) in pins {
                self.collect_pin(column, page, &mut next);
            }
        } else if !rows.is_empty() {
            let pins = columns
                .iter()
                .flat_map(|&column| rows.iter().map(move |&row| (column as usize, row as usize)));
            for (column, row) in pins {
                self.collect_pin(column, row >> self.page_shift, &mut next);
            }
        } else {
            // An empty window pins no page.
        }

        let access = self.next_access();
        let previous = std::mem::replace(&mut self.read_pins, next);
        self.replace_pins(previous, READ_PIN);

        for &id in &self.read_pins {
            let record = &self.records[id];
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

            let pages = first_row >> self.page_shift..=(end_row - 1) >> self.page_shift;
            let pins = (first_col..end_col)
                .flat_map(|column| pages.clone().map(move |page| (column, page)));
            for (column, page) in pins {
                self.collect_pin(column, page, &mut next);
            }
        }

        let previous = std::mem::replace(&mut self.viewport_pins, next);
        self.replace_pins(previous, VIEWPORT_PIN);
    }

    /// Moves `pin` from `previous` to the pages of the current list for `pin`,
    /// which it sorts and deduplicates. Unpinned resident pages return to
    /// eviction order; newly pinned ones leave it.
    fn replace_pins(&mut self, mut previous: Vec<SlabId<PageRecord>>, pin: u8) {
        let current = sort_dedup(if pin == READ_PIN {
            std::mem::take(&mut self.read_pins)
        } else {
            std::mem::take(&mut self.viewport_pins)
        });

        for &id in &previous {
            if current.binary_search(&id).is_ok() {
                continue;
            }

            let record = &mut self.records[id];
            record.pins &= !pin;

            if record.is_evictable() {
                self.lru_queue(id);
            }

            self.release_if_empty(id);
        }

        for &id in &current {
            let record = &mut self.records[id];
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

    #[inline]
    const fn calculated_split(&self, row: usize) -> (usize, usize) {
        let rows = self.calculated_rows();
        (row >> self.calculated_shift, row & (rows - 1))
    }

    #[inline]
    pub(super) const fn calculated_rows(&self) -> usize {
        1 << self.calculated_shift
    }

    #[inline]
    fn calculated_id(&self, column: usize, index: usize) -> SlabId<CalculatedBlock> {
        SlabId::from_raw(self.calculated.get(column, index))
    }

    #[inline(never)]
    pub(super) fn calculated_at(&self, row: usize, column: usize) -> Option<(u8, u64)> {
        let (index, offset) = self.calculated_split(row);
        let block = self.calculated_id(column, index);
        if block.is_none() {
            return None;
        }

        let value = self.calculated_blocks[block].values[offset];
        (value != ABSENT_TAG).then(|| decode_cell(value))
    }

    /// The calculated block of (`column`, `index`), allocating it when absent.
    /// `None` when memory runs out.
    fn calculated_block_or_insert(
        &mut self,
        column: usize,
        index: usize,
    ) -> Option<SlabId<CalculatedBlock>> {
        let existing = self.calculated_id(column, index);
        if existing.is_some() {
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
            column: column as u32,
            block: index as u32,
            cells: 0,
            values,
        };
        let id = allocate(
            &mut self.calculated_blocks,
            &mut self.free_calculated_blocks,
            block,
        );
        self.calculated.set(column, index, id.raw());
        Some(id)
    }

    #[inline(never)]
    pub(super) fn set_calculated(
        &mut self,
        row: usize,
        column: usize,
        kind: u8,
        payload: u64,
    ) -> bool {
        let (index, offset) = self.calculated_split(row);
        let Some(id) = self.calculated_block_or_insert(column, index) else {
            return false;
        };

        let block = &mut self.calculated_blocks[id];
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
        let blocks = r0 >> self.calculated_shift..=r1 >> self.calculated_shift;
        (c0..=c1)
            .flat_map(|column| blocks.clone().map(move |index| (column, index)))
            .all(|(column, index)| self.calculated_block_or_insert(column, index).is_some())
    }

    #[inline(never)]
    pub(super) fn remove_calculated(&mut self, row: usize, column: usize) {
        let (index, offset) = self.calculated_split(row);
        let id = self.calculated_id(column, index);
        if id.is_none() {
            return;
        }

        let block = &mut self.calculated_blocks[id];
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

    fn free_calculated_block(&mut self, id: SlabId<CalculatedBlock>) {
        let block = &mut self.calculated_blocks[id];
        self.calculated
            .clear(block.column as usize, block.block as usize);
        block.column = FREE_ENTRY;
        block.values = Vec::new();
        self.free_calculated_blocks.push(id);
    }

    /// Releases calculated blocks that hold no result.
    pub(super) fn compact_calculated(&mut self) {
        for id in SlabId::all(&self.calculated_blocks) {
            let block = &self.calculated_blocks[id];
            if block.column != FREE_ENTRY && block.cells == 0 {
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
            .filter(|block| block.column != FREE_ENTRY)
    }

    /// Visits every physical payload: clean pages, including rows a dirty
    /// slot shadows, dirty slots and calculated results.
    pub(super) fn visit_payloads(&self, mut visit: impl FnMut(u64)) {
        for record in self.live_records().filter(|record| record.clean.is_some()) {
            for &payload in &self.clean[record.clean].payload {
                visit(payload);
            }
        }

        let results = self
            .live_calculated()
            .flat_map(|block| block.values.iter().copied())
            .filter(|&value| value != ABSENT_TAG);
        for value in results {
            visit(value);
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
            for payload in &mut self.clean[record.clean].payload {
                remap(payload);
            }
        }

        let results = self
            .calculated_blocks
            .iter_mut()
            .filter(|block| block.column != FREE_ENTRY)
            .flat_map(|block| block.values.iter_mut())
            .filter(|value| **value != ABSENT_TAG);
        for value in results {
            remap(value);
        }

        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.revision != FREE_SLOT)
        {
            remap(&mut slot.payload);
        }
    }

    /// Clean loaded cells a dirty slot does not shadow, as `(row, column, page, offset)`.
    fn visible_clean_cells(&self) -> impl Iterator<Item = (usize, usize, &CleanPage, usize)> {
        self.live_records()
            .filter(|record| record.clean.is_some())
            .flat_map(move |record| {
                let clean = &self.clean[record.clean];
                let column = record.column as usize;
                let first_row = (record.page as usize) << self.page_shift;
                (0..self.chunk_rows).filter_map(move |offset| {
                    let row = first_row + offset;
                    let visible = bit(&clean.loaded, offset) && !self.is_dirty(row, column);
                    visible.then_some((row, column, clean, offset))
                })
            })
    }

    pub(super) fn persisted_coordinates(&self) -> Vec<CellKey> {
        let mut coordinates: Vec<CellKey> = self
            .visible_clean_cells()
            .filter(|&(_, _, clean, offset)| {
                clean.kind[offset] != KIND_EMPTY || clean.style[offset] != 0
            })
            .map(|(row, column, _, _)| (row as u32, column as u32))
            .collect();

        coordinates.extend(
            self.live_slots()
                .filter(|slot| slot.kind != KIND_EMPTY || slot.style != 0)
                .map(|slot| {
                    let (row, column) = self.slot_cell(slot);
                    (row as u32, column as u32)
                }),
        );
        coordinates
    }

    pub(super) fn dirty_coordinates(&self) -> Vec<f64> {
        let mut keys: Vec<(usize, usize)> =
            self.live_slots().map(|slot| self.slot_cell(slot)).collect();
        keys.sort_unstable();

        let mut coordinates = Vec::with_capacity(keys.len().saturating_mul(2));
        for (row, column) in keys {
            coordinates.push(row as f64);
            coordinates.push(column as f64);
        }

        coordinates
    }

    /// Clean page bytes, the quantity the byte budget limits.
    pub(super) fn byte_len(&self) -> usize {
        self.live_records()
            .filter(|record| record.clean.is_some())
            .map(|record| self.clean[record.clean].byte_len())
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
                size_of::<DirtyBlock>()
                    + block.offsets.len() * size_of::<u16>()
                    + block.slots.len() * size_of::<u32>()
            })
            .sum::<usize>();
        let revisions = self
            .revisions
            .iter()
            .map(|list| size_of::<RevisionSlots>() + list.slots.len() * size_of::<u32>())
            .sum::<usize>();
        let singles =
            (self.single_blocks.len() - self.free_single_blocks.len()) * size_of::<SingleBlock>();

        blocks + singles + revisions + self.dirty_cells() * size_of::<DirtySlot>()
    }

    pub(super) fn loaded_cells(&self) -> usize {
        let clean = self
            .live_records()
            .filter(|record| record.clean.is_some())
            .map(|record| {
                self.clean[record.clean]
                    .loaded
                    .iter()
                    .map(|word| word.count_ones() as usize)
                    .sum::<usize>()
            })
            .sum::<usize>();
        let dirty_only = self
            .live_slots()
            .filter(|slot| {
                let (row, column) = self.slot_cell(slot);
                !self.clean_loaded(row, column)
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
            &self.read_pins,
            &self.viewport_pins,
            &self.scratch,
        ] {
            indexes.add_vec::<SlabId<PageRecord>>(list.len(), list.capacity());
        }
        indexes.add_vec::<SlabId<CleanPage>>(self.free_clean.len(), self.free_clean.capacity());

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
}

#[cfg(test)]
mod tests {
    use super::{
        Directory, DirtyBlock, DirtyRowWrite, DirtySlot, PagedCell, PagedStorage, SourceCell,
        DIRTY_BLOCK_ROWS, NONE,
    };
    use crate::tests::support::xorshift as next_random;
    use crate::transfer::{Reader, Writer};
    use crate::types::{KIND_EMPTY, KIND_FORMULA, KIND_NUMBER, KIND_STRING};

    const ROWS: usize = 4;
    const TRANSFER_TAG: u32 = 1;

    /// Where a source cell's value lives, as `read` reports it.
    #[derive(Clone, Copy)]
    pub(super) enum Residency {
        Unloaded,
        /// Its loaded page holds it, with no edit over it.
        Loaded,
        Edited,
    }

    impl Residency {
        pub(super) const fn loaded(edited: bool) -> Self {
            if edited {
                Self::Edited
            } else {
                Self::Loaded
            }
        }
    }

    /// The source cell that `read` reports, written on one line.
    pub(super) const fn source(
        kind: u8,
        payload: u64,
        style: u32,
        residency: Residency,
    ) -> PagedCell {
        PagedCell {
            kind,
            payload,
            style,
            loaded: !matches!(residency, Residency::Unloaded),
            dirty: matches!(residency, Residency::Edited),
        }
    }

    fn budget_for(pages: usize) -> usize {
        PagedStorage::new(ROWS, 0, 0).unwrap().chunk_bytes() * pages
    }

    fn load(storage: &mut PagedStorage, page: usize, column: usize, payload: u64) {
        assert!(storage.hydrate(
            page * ROWS,
            column,
            SourceCell::new(KIND_NUMBER, payload, 0)
        ));
    }

    fn is_resident(storage: &PagedStorage, page: usize, column: usize) -> bool {
        storage.clean_loaded(page * ROWS, column)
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
                source(KIND_NUMBER, row as u64, 0, Residency::Edited)
            );
        }

        assert_eq!(
            storage.read(1, 0),
            source(KIND_EMPTY, 0, 0, Residency::Unloaded)
        );
        assert!(storage.mark_clean(2, 0));
        assert_eq!(
            storage.read(3, 0),
            source(KIND_NUMBER, 3, 0, Residency::Edited)
        );
        assert!(storage.mark_clean(71, 0));
        assert_eq!(
            storage.read(70, 0),
            source(KIND_NUMBER, 70, 0, Residency::Edited)
        );

        storage.acknowledge_revision(1);
        for (index, &row) in order.iter().enumerate() {
            let dirty = revision_of(index) == 2 && row != 2 && row != 71;
            assert_eq!(
                storage.read(row, 0),
                source(KIND_NUMBER, row as u64, 0, Residency::loaded(dirty))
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
        assert_eq!(
            storage.read(1, 0),
            source(KIND_NUMBER, 10, 0, Residency::Edited)
        );
        assert_eq!(storage.calculated_at(2, 0), Some((KIND_NUMBER, 20)));

        storage.remove_calculated(2, 0);
        assert!(!storage.has_calculated());
        storage.acknowledge_revision(4);
        assert_eq!(
            storage.read(1, 0),
            source(KIND_NUMBER, 10, 0, Residency::Edited),
            "revision 5 owns the cell"
        );
        storage.acknowledge_revision(5);
        assert_eq!(
            storage.read(1, 0),
            source(KIND_NUMBER, 10, 0, Residency::Loaded)
        );
        assert_eq!(
            storage.read(0, 0),
            source(KIND_EMPTY, 0, 0, Residency::Unloaded)
        );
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

        let block_each = EDITS * (size_of::<DirtyBlock>() + size_of::<DirtySlot>());
        assert!(storage.dirty_byte_len() < block_each);
    }

    #[test]
    fn dirty_overlay_limit_fails_closed_without_changing_existing_cells() {
        let mut storage = PagedStorage::new(ROWS, 0, 2).unwrap();
        assert!(storage.write(0, 0, SourceCell::new(KIND_EMPTY, 1, 0), Some(1)));
        assert!(storage.write(4, 0, SourceCell::new(KIND_EMPTY, 2, 0), Some(1)));
        assert!(!storage.write(8, 0, SourceCell::new(KIND_EMPTY, 3, 0), Some(1)));
        assert_eq!(storage.dirty_cells(), 2);
        assert_eq!(
            storage.read(8, 0),
            source(KIND_EMPTY, 0, 0, Residency::Unloaded)
        );
        assert!(storage.write(0, 0, SourceCell::new(KIND_EMPTY, 4, 0), Some(2)));
        assert_eq!(
            storage.read(0, 0),
            source(KIND_EMPTY, 4, 0, Residency::Edited)
        );
    }

    #[test]
    fn transfer_keeps_dirty_slots_and_calculated_blocks() {
        let mut storage = PagedStorage::new(ROWS, budget_for(2), 4).unwrap();
        load(&mut storage, 0, 0, 1);
        load(&mut storage, 1, 0, 2);
        assert!(storage.write(5, 1, SourceCell::new(KIND_NUMBER, 30, 7), Some(9)));
        assert!(storage.set_calculated(3, 1, KIND_NUMBER, 40));

        let mut restored = transferred(&storage);

        assert_eq!(
            restored.read(5, 1),
            source(KIND_NUMBER, 30, 7, Residency::Edited)
        );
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
                .flat_map(|(column, pages)| {
                    pages
                        .iter_mut()
                        .enumerate()
                        .map(move |(page, state)| (column, page, state))
                })
        }

        fn load(&mut self, page: usize, column: usize) {
            if self.columns[column][page].resident {
                self.read(page, column);
                return;
            }

            // Evicts until the new page fits or no unpinned page is left.
            while let Some((column, page)) = self.page_to_evict() {
                self.columns[column][page].resident = false;
            }

            let access = self.access();
            let loaded = &mut self.columns[column][page];
            loaded.resident = true;
            loaded.access = access;
        }

        /// The oldest unpinned resident page while the resident pages are
        /// at the limit.
        fn page_to_evict(&mut self) -> Option<(usize, usize)> {
            let resident = self.columns.iter().flatten().filter(|page| page.resident);
            if resident.count() < self.resident_limit {
                return None;
            }
            self.pages()
                .filter(|(_, _, page)| page.is_evictable())
                .min_by_key(|&(column, page, ref state)| (state.access, column, page))
                .map(|(column, page, _)| (column, page))
        }

        fn read(&mut self, page: usize, column: usize) {
            let access = self.access();
            let read = &mut self.columns[column][page];
            if read.resident {
                read.access = access;
            }
        }

        /// Read pins replace the previous ones and share one access.
        fn pin_read_window(&mut self, column: usize, pages: std::ops::Range<usize>) {
            let access = self.access();
            for (pinned_col, page, state) in self.pages() {
                state.read_pinned = pinned_col == column && pages.contains(&page);
            }
            let touched = self
                .pages()
                .filter(|(_, _, state)| state.read_pinned && state.resident);
            for (_, _, state) in touched {
                state.access = access;
            }
        }

        fn pin_viewport(&mut self, column: usize, pages: std::ops::Range<usize>) {
            for (pinned_col, page, state) in self.pages() {
                state.viewport_pinned = pinned_col == column && pages.contains(&page);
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
                random_eviction_step(&mut storage, &mut model, &mut seed, step);
                let context = format!("sheet {sheet}, step {step}");
                assert_model_residents(&storage, &mut model, &context);
            }
        }
    }

    /// `storage` holds the resident pages `model` holds.
    fn assert_model_residents(storage: &PagedStorage, model: &mut EvictionModel, context: &str) {
        for (column, page, state) in model.pages() {
            assert_eq!(
                is_resident(storage, page, column),
                state.resident,
                "{context}, page {page}, col {column}"
            );
        }
    }

    /// One random load, read, pin or transfer, on `storage` and on `model`.
    fn random_eviction_step(
        storage: &mut PagedStorage,
        model: &mut EvictionModel,
        seed: &mut u32,
        step: usize,
    ) {
        const COLS: usize = 3;
        const PAGES: usize = 12;
        let column = next_random(seed, COLS);
        let page = next_random(seed, PAGES);
        let pages = page..(page + next_random(seed, 3)).min(PAGES);
        match next_random(seed, 10) {
            0..=3 => {
                load(storage, page, column, step as u64);
                model.load(page, column);
            }
            4..=6 => {
                storage.read(page * ROWS + next_random(seed, ROWS), column);
                model.read(page, column);
            }
            7 => {
                let rows = pages.start * ROWS..pages.end * ROWS;
                storage.pin_read_window(rows.start, rows.end, &[], &[column as u32]);
                model.pin_read_window(column, pages);
            }
            8 => {
                let [first, end] = [pages.start, pages.end].map(|page| (page * ROWS) as u32);
                storage.pin_viewport_bands(&[first, end, column as u32, column as u32 + 1]);
                model.pin_viewport(column, pages);
            }
            _ => *storage = transferred(storage),
        }
    }

    /// What [`PagedStorage::write_column`] does for one cell, through the
    /// single-cell writes.
    fn write_one_cell(
        storage: &mut PagedStorage,
        column: usize,
        (row, kind, payload, style): (usize, u8, u64, u32),
        dirty: DirtyRowWrite,
    ) {
        if dirty == DirtyRowWrite::Update {
            storage.remove_calculated(row, column);
            assert!(
                storage.write(row, column, SourceCell::new(kind, payload, style), None),
                "an unrevisioned write is accepted"
            );
        } else if storage.hydrate(row, column, SourceCell::new(kind, payload, style)) {
            storage.remove_calculated(row, column);
        }
    }

    fn assert_same_cells(actual: &PagedStorage, expected: &PagedStorage, rows: usize) {
        for (row, column) in (0..2).flat_map(|column| (0..rows).map(move |row| (row, column))) {
            assert_eq!(actual.read(row, column), expected.read(row, column));
            assert_eq!(
                actual.calculated_at(row, column),
                expected.calculated_at(row, column)
            );
        }
        assert_eq!(actual.dirty_coordinates(), expected.dirty_coordinates());
    }

    /// Column writes of 400 random page loads leave the cells, dirty edits and
    /// resident pages that one cell write at a time leaves.
    #[test]
    fn column_writes_match_cell_writes() {
        const SHEETS: u32 = 400;
        for sheet in 0..SHEETS {
            column_writes_match_on_sheet(sheet);
        }
    }

    /// One random sheet of [`column_writes_match_cell_writes`].
    fn column_writes_match_on_sheet(sheet: u32) {
        const PAGES: usize = 16;
        let mut seed = 0x2545_f491 ^ (sheet + 1).wrapping_mul(0x9e37_79b9);
        let mut random = |bound: usize| next_random(&mut seed, bound);
        let budget = budget_for(1 + random(PAGES));
        let mut cells = PagedStorage::new(ROWS, budget, 64).unwrap();
        let mut columns = PagedStorage::new(ROWS, budget, 64).unwrap();
        for _ in 0..random(12) {
            let (row, column) = (random(PAGES * ROWS), random(2));
            let number = SourceCell::new(KIND_NUMBER, random(100) as u64, 1);
            let calculated_row = random(PAGES * ROWS);
            for storage in [&mut cells, &mut columns] {
                assert!(storage.write(row, column, number, Some(7)));
                assert!(storage.set_calculated(calculated_row, column, KIND_NUMBER, 3));
            }
        }

        for load in 0..8 {
            write_random_column(&mut cells, &mut columns, &mut random, load);
            let pages = (0..2).flat_map(|column| (0..PAGES + 4).map(move |page| (column, page)));
            for (column, page) in pages {
                assert_eq!(
                    is_resident(&columns, page, column),
                    is_resident(&cells, page, column),
                    "sheet {sheet}, load {load}, page {page}, col {column}"
                );
            }
        }

        assert_same_cells(&columns, &cells, (PAGES + 4) * ROWS);
    }

    /// One random run of rows written cell by cell to `cells` and as one
    /// column write to `columns`.
    fn write_random_column(
        cells: &mut PagedStorage,
        columns: &mut PagedStorage,
        random: &mut dyn FnMut(usize) -> usize,
        load: usize,
    ) {
        const PAGES: usize = 16;
        let column = random(2);
        let start = random(PAGES * ROWS);
        let length = 1 + random(3 * ROWS);
        let dirty = if random(2) == 0 {
            DirtyRowWrite::Keep
        } else {
            DirtyRowWrite::Update
        };
        let rows: Vec<usize> = if random(4) == 0 {
            (start..start + length).rev().collect()
        } else {
            (start..start + length).collect()
        };
        let value = |row: usize| (row, KIND_NUMBER, (load * 1000 + row) as u64, 2);

        for &row in &rows {
            write_one_cell(cells, column, value(row), dirty);
        }
        columns.write_column(column, rows.len(), &|index| value(rows[index]), dirty);
    }
}
