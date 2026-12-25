//! Workbook-owned formula entries. Cell addresses locate slots; graph walks use ids.

mod saved_formulas;

use crate::convert::usize_from_u32;
use crate::eval::KnownList;
use rustc_hash::FxHashMap;
pub(crate) use saved_formulas::ChangedFormulas;
pub(crate) use saved_formulas::SavedFormula;
use saved_formulas::SavedFormulas;

use crate::calc::{for_each_table_ref, unresolved_sheet_names, Ast, TableRows};
use crate::convert::{div_floor, rem_floor};
use crate::memory::{StoreMemoryStats, FORMULAS};
use crate::sheet_handle::SheetHandle;
use crate::types::{
    AbsCellKey, CellKey, CellRange, EvalResult, FormulaEntry, FormulaError, FormulaResult,
};

const NO_FREE_SLOT: u32 = u32::MAX;
const BITS_PER_WORD: usize = u64::BITS as usize;
/// Pass order entries kept between passes: 16 KB, enough for the formulas
/// a typical edit reaches, so those passes allocate no order list.
const RETAINED_ORDER_CAPACITY: usize = 4096;
const SLOT_GROWTH_DIVISOR: usize = 8;
const MIN_SLOT_GROWTH: usize = 1;

/// Below this many slots, location growth takes several steps at once.
const DOUBLING_SLOT_LIMIT: usize = 4096;

// Entry pages hold one membership word of ids (64 slots) each. Growth adds a
// page and never moves the entries of earlier pages. It is also the smallest
// location capacity.
const SLOT_PAGE_LEN: usize = BITS_PER_WORD;

/// The location capacity after `len` slots fill it. Every capacity is a step
/// of one eighth from the last, so a large store keeps the same bounded
/// slack. A small store takes several steps at once, until its capacity at
/// least doubles, so loading copies the array a few times instead of tens.
fn location_capacity_after(length: usize) -> usize {
    let target = if length < DOUBLING_SLOT_LIMIT {
        length.saturating_mul(2).max(SLOT_PAGE_LEN)
    } else {
        length + 1
    };

    let mut capacity = length;
    while capacity < target {
        capacity = capacity.saturating_add(
            capacity
                .div_euclid(SLOT_GROWTH_DIVISOR)
                .max(MIN_SLOT_GROWTH),
        );
    }
    capacity
}

/// Stable workbook identity; moving a cell changes its location, not this id.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub(crate) struct FormulaId(u32);

// Formula ids fill the dependency index, the worklists and every slot table.
assert_size!(FormulaId, 4);

impl FormulaId {
    /// Locate dense state without hashing a cell address.
    #[inline]
    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }

    /// The id as a 32-bit integer, for packed sort keys.
    pub(crate) const fn raw(self) -> u32 {
        self.0
    }
}

/// A set of formula ids, one bit per id, with a member count so the empty
/// check is constant-time. A pass keeps its selected, settled, pulled and
/// active formulas in such sets; the store keeps its volatile, SUBTOTAL and
/// GETPIVOTDATA formulas in them.
#[derive(Default)]
pub(crate) struct FormulaBits {
    words: Vec<u64>,
    count: usize,
}

impl FormulaBits {
    /// Test membership without allocating words for an unseen id.
    #[inline]
    pub(crate) fn contains(&self, id: FormulaId) -> bool {
        let index = id.index();
        self.words
            .get(div_floor(index, BITS_PER_WORD))
            .is_some_and(|word| word & (1u64 << rem_floor(index, BITS_PER_WORD)) != 0)
    }

    /// Return whether this id is new, so a worklist can reject duplicates.
    /// Every pass step calls this per formula, so the common case is inline
    /// and only growing the words is out of line.
    #[inline]
    pub(crate) fn insert(&mut self, id: FormulaId) -> bool {
        let index = id.index();
        let word = index.div_euclid(BITS_PER_WORD);
        if self.words.len() <= word {
            self.grow_to(word);
        }
        let mask = 1u64 << (index % BITS_PER_WORD);
        let Some(bits) = self.words.get_mut(word) else {
            return false;
        };
        if *bits & mask != 0 {
            return false;
        }
        *bits |= mask;
        self.count += 1;
        true
    }

    /// Adds words up to and including `word`.
    #[cold]
    #[inline(never)]
    fn grow_to(&mut self, word: usize) {
        if self.words.capacity() == 0 {
            self.words.reserve_exact(word + 1);
        }
        self.words.resize(word + 1, 0);
    }

    /// Remove membership while keeping the empty check constant-time.
    #[inline]
    pub(crate) fn remove(&mut self, id: FormulaId) -> bool {
        let index = id.index();
        let Some(word) = self.words.get_mut(index.div_euclid(BITS_PER_WORD)) else {
            return false;
        };
        let mask = 1u64 << (index % BITS_PER_WORD);
        if *word & mask == 0 {
            return false;
        }
        *word &= !mask;
        self.count -= 1;
        true
    }

    /// Clears every bit in one pass over the words, keeping their storage.
    pub(crate) fn clear_all(&mut self) {
        if self.count != 0 {
            self.words.fill(0);
            self.count = 0;
        }
    }

    /// Empty membership permits flag storage to be released.
    pub(crate) const fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.bit_ids()
    }

    fn bit_ids(&self) -> FormulaBitIds<'_> {
        FormulaBitIds {
            words: self.words.iter(),
            base: 0,
            remaining: 0,
        }
    }

    /// Do not retain a flag buffer after its last formula is removed.
    pub(crate) fn release_if_empty(&mut self) {
        if self.is_empty() {
            self.words = Vec::new();
        }
    }

    /// Count owned capacity separately from allocator-private overhead.
    pub(crate) const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<u64>(self.words.len(), self.words.capacity());
    }
}

struct FormulaBitIds<'a> {
    words: std::slice::Iter<'a, u64>,
    base: usize,
    remaining: u64,
}

impl Iterator for FormulaBitIds<'_> {
    type Item = FormulaId;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.remaining != 0 {
                let bit = self.remaining.trailing_zeros() as usize;
                self.remaining &= self.remaining - 1;
                return Some(FormulaId((self.base - BITS_PER_WORD + bit) as u32));
            }

            self.remaining = *self.words.next()?;
            self.base += BITS_PER_WORD;
        }
    }
}

struct FormulaFlagKeys<'a> {
    ids: FormulaBitIds<'a>,
    locations: &'a [AbsCellKey],
    sheet: Option<SheetHandle>,
}

impl FormulaFlagKeys<'_> {
    #[inline(never)]
    fn next_flag_family(&mut self) -> Option<CellKey> {
        let sheet = self.sheet?;
        loop {
            let id = self.ids.next()?;
            let key = self.locations.get(id.index())?;
            if key.sheet == sheet {
                return Some(key.local());
            }
        }
    }
}

impl Iterator for FormulaFlagKeys<'_> {
    type Item = CellKey;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_flag_family()
    }
}

enum FormulaSlot {
    Occupied(FormulaEntry),
    Vacant(u32),
}

// A vacant slot holds its link without adding bytes per live formula.
const _: () = assert!(
    size_of::<FormulaSlot>() == size_of::<Option<FormulaEntry>>(),
    "FormulaSlot outgrew Option<FormulaEntry>: measure, then change this check"
);

/// Own entries in small pages so growth never moves the whole formula table.
#[derive(Default)]
pub(crate) struct FormulaStore {
    locations: Vec<AbsCellKey>,
    entries: Vec<Vec<FormulaSlot>>,
    free_head: Option<FormulaId>,
    // Removed ids stay retired until the graph edit owns their old read sets.
    retired_head: Option<FormulaId>,
    retired_tail: Option<FormulaId>,
    volatile: FormulaBits,
    subtotals: FormulaBits,
    /// The formulas that name a sheet the workbook does not have, use a
    /// table or call GETPIVOTDATA. Absent in the usual workbook, so it adds
    /// one word.
    references: Option<Box<ReferenceUsers>>,
    /// During a step that may be taken back.
    saved: Option<Box<SavedFormulas>>,
}

/// How one formula uses tables: the table slot it reads and how, or
/// [`TableUses::SEVERAL`] when it reads more than one table.
#[derive(Clone, Copy)]
struct TableUses {
    slot: u16,
    kinds: u8,
}

impl TableUses {
    /// Reads rows of the table: a whole column, its header or its totals. Or
    /// reads its own row, which is not in the table until the table grows.
    const SPANNING: u8 = 1;
    /// Reads only its own row of the table (`[@Column]`).
    const ROW: u8 = 2;
    /// Holds a table reference no table binds yet.
    const UNBOUND: u8 = 4;
    /// Reads more than one table; every table edit lists it.
    const SEVERAL: u8 = 8;

    /// Whether an edit of table `slot` changes the formula's cells. With
    /// `own_rows` the edit also moves or shrinks the rows a `[@Column]` reads.
    const fn uses(self, slot: u16, own_rows: bool) -> bool {
        let kinds = if own_rows {
            Self::SPANNING | Self::ROW
        } else {
            Self::SPANNING
        };
        self.kinds & Self::SEVERAL != 0 || (self.slot == slot && self.kinds & kinds != 0)
    }
}

/// The formulas that use tables, with how they use them. A table edit
/// changes the cells of the formulas that read its rows, and of its
/// `[@Column]` formulas only when the rows of the table move or shrink, so
/// appending a row touches no `[@Column]` formula.
#[derive(Default)]
struct TableUsers {
    by_formula: FxHashMap<FormulaId, TableUses>,
}

impl TableUsers {
    fn record(&mut self, id: FormulaId, ast: &Ast) {
        let mut uses = TableUses { slot: 0, kinds: 0 };
        for_each_table_ref(ast, &mut |reference| {
            let Some(bound) = reference else {
                uses.kinds |= TableUses::UNBOUND;
                return;
            };
            if uses.kinds & (TableUses::SPANNING | TableUses::ROW) != 0 && uses.slot != bound.table
            {
                uses.kinds |= TableUses::SEVERAL;
            }
            uses.slot = bound.table;
            uses.kinds |= if bound.section == TableRows::ThisRow && bound.rows.count > 0 {
                TableUses::ROW
            } else {
                TableUses::SPANNING
            };
        });
        if uses.kinds != 0 {
            self.by_formula.insert(id, uses);
        }
    }

    fn add_memory_stats(&self, formulas: &mut crate::memory::MemoryOwnerStats) {
        formulas.add_hash_table::<FormulaId, TableUses>(
            self.by_formula.len(),
            self.by_formula.capacity(),
        );
    }
}

/// The formulas an edit elsewhere has to find: those that name a sheet the
/// workbook does not have, those that use a table, and those that call
/// GETPIVOTDATA. A sheet that appears finds its formulas by a scan, since
/// few formulas name a missing sheet.
#[derive(Default)]
struct ReferenceUsers {
    /// The missing sheet names each formula holds, each once.
    missing_sheets: FxHashMap<FormulaId, Vec<String>>,
    tables: TableUsers,
    /// The formulas that call GETPIVOTDATA.
    pivot_readers: FormulaBits,
}

impl ReferenceUsers {
    fn add_memory_stats(&self, formulas: &mut crate::memory::MemoryOwnerStats) {
        formulas.add_payload(size_of::<Self>(), size_of::<Self>());
        formulas.add_hash_table::<FormulaId, Vec<String>>(
            self.missing_sheets.len(),
            self.missing_sheets.capacity(),
        );
        for names in self.missing_sheets.values() {
            formulas.add_vec::<String>(names.len(), names.capacity());
            for name in names {
                formulas.add_payload(name.len(), name.capacity());
            }
        }
        self.tables.add_memory_stats(formulas);
        self.pivot_readers.add_memory_stats(formulas);
    }

    fn is_empty(&self) -> bool {
        if !self.pivot_readers.is_empty() {
            return false;
        }
        self.missing_sheets.is_empty() && self.tables.by_formula.is_empty()
    }
}

/// The slot of `id` in the entry pages, borrowing only the pages.
fn slot_in(entries: &[Vec<FormulaSlot>], id: FormulaId) -> Option<&FormulaSlot> {
    let index = id.index();
    entries
        .get(index.div_euclid(SLOT_PAGE_LEN))?
        .get(index % SLOT_PAGE_LEN)
}

impl FormulaStore {
    fn slot(&self, id: FormulaId) -> Option<&FormulaSlot> {
        slot_in(&self.entries, id)
    }

    fn slot_mut(&mut self, id: FormulaId) -> Option<&mut FormulaSlot> {
        let index = id.index();
        self.entries
            .get_mut(index.div_euclid(SLOT_PAGE_LEN))?
            .get_mut(index % SLOT_PAGE_LEN)
    }

    /// Check before a source write so an exhausted id space changes no cell.
    pub(crate) fn can_allocate(&self) -> bool {
        match self.free_head {
            Some(id) => {
                matches!(self.slot(id), Some(FormulaSlot::Vacant(_)))
                    && self.locations.get(id.index()).is_some()
            }
            None => self.locations.len() < NO_FREE_SLOT as usize,
        }
    }

    /// The same for a list of writes. Slots that are free already don't count.
    pub(crate) const fn can_allocate_all(&self, count: usize) -> bool {
        count <= usize_from_u32(NO_FREE_SLOT).saturating_sub(self.locations.len())
    }

    /// Every occupied slot with its location, for invariant checks.
    #[cfg(test)]
    pub(crate) fn occupied(&self) -> impl Iterator<Item = (FormulaId, AbsCellKey)> + '_ {
        (0..self.locations.len() as u32)
            .map(FormulaId)
            .filter_map(|id| Some((id, self.location(id).filter(|_| self.get(id).is_some())?)))
    }

    /// Resolve moved cells without keeping pointers in a pass worklist.
    #[inline]
    pub(crate) fn location(&self, id: FormulaId) -> Option<AbsCellKey> {
        self.locations.get(id.index()).copied()
    }

    /// A vacant id has no source, even before it returns to the free list.
    #[inline]
    pub(crate) fn get(&self, id: FormulaId) -> Option<&FormulaEntry> {
        match self.slot(id)? {
            FormulaSlot::Occupied(entry) => Some(entry),
            FormulaSlot::Vacant(_) => None,
        }
    }

    /// Let source edits update an entry without changing its stable id.
    pub(crate) fn get_mut(&mut self, id: FormulaId) -> Option<&mut FormulaEntry> {
        self.save(id);
        match self.slot_mut(id)? {
            FormulaSlot::Occupied(entry) => Some(entry),
            FormulaSlot::Vacant(_) => None,
        }
    }

    /// Records `id` in the volatile, subtotal and reference sets its entry
    /// belongs to; also after an in-place rewrite of the entry.
    pub(crate) fn track(&mut self, id: FormulaId) {
        self.track_references(id);
        let (volatile, subtotal) = self.get(id).map_or((false, false), |entry| {
            (entry.volatile(), entry.calls_subtotal())
        });
        if volatile {
            self.volatile.insert(id);
        } else {
            self.volatile.remove(id);
            self.volatile.release_if_empty();
        }
        if subtotal {
            self.subtotals.insert(id);
        } else {
            self.subtotals.remove(id);
            self.subtotals.release_if_empty();
        }
    }

    fn track_references(&mut self, id: FormulaId) {
        let stored = match slot_in(&self.entries, id) {
            Some(FormulaSlot::Occupied(entry)) => Some(entry),
            Some(FormulaSlot::Vacant(_)) | None => None,
        };
        // Every formula without these flags skips the walks.
        let missing = stored.is_some_and(FormulaEntry::waits_for_sheet);
        let table_tree = stored
            .filter(|entry| entry.uses_tables())
            .and_then(|entry| entry.ast.as_ref());
        let pivot_reader = stored.is_some_and(FormulaEntry::calls_pivot_data);
        if !missing && table_tree.is_none() && !pivot_reader && self.references.is_none() {
            return;
        }
        let mut names = Vec::new();
        if missing {
            if let Some(ast) = stored.and_then(|entry| entry.ast.as_ref()) {
                unresolved_sheet_names(ast, &mut names);
            }
        }
        let index = self.references.get_or_insert_with(Box::default);
        index.missing_sheets.remove(&id);
        if !names.is_empty() {
            index.missing_sheets.insert(id, unique_names(names));
        }
        index.tables.by_formula.remove(&id);
        if let Some(ast) = table_tree {
            index.tables.record(id, ast);
        }
        // A workbook without GETPIVOTDATA readers keeps an empty set, so
        // `remove` stops at its bounds check and nothing is released.
        if pivot_reader {
            index.pivot_readers.insert(id);
        } else if index.pivot_readers.remove(id) {
            index.pivot_readers.release_if_empty();
        } else {
            // Never a pivot reader: nothing to release.
        }
        if index.is_empty() {
            self.references = None;
        }
    }

    /// The formulas that name the missing sheet `key` (normalized).
    pub(crate) fn unresolved_sheet_users(&self, key: &String) -> Vec<FormulaId> {
        let Some(index) = &self.references else {
            return Vec::new();
        };
        index
            .missing_sheets
            .iter()
            .filter_map(|(&id, names)| names.contains(key).then_some(id))
            .collect()
    }

    /// The formulas whose cells an edit of table slot `table` changes: those
    /// that read its rows, and with `own_rows` also its `[@Column]` formulas.
    pub(crate) fn table_users(&self, table: u16, own_rows: bool) -> Vec<FormulaId> {
        self.table_users_where(|uses| uses.uses(table, own_rows))
    }

    /// The formulas that hold a table reference no table binds yet.
    pub(crate) fn unbound_table_users(&self) -> Vec<FormulaId> {
        self.table_users_where(|uses| uses.kinds & TableUses::UNBOUND != 0)
    }

    fn table_users_where(&self, keep: impl Fn(TableUses) -> bool) -> Vec<FormulaId> {
        let Some(index) = &self.references else {
            return Vec::new();
        };
        index
            .tables
            .by_formula
            .iter()
            .filter_map(|(&id, &uses)| keep(uses).then_some(id))
            .collect()
    }

    /// Reuse a free slot or add one at the end. Source writes check
    /// [`Self::can_allocate`] first, so an exhausted id space changes no cell.
    #[inline(never)]
    pub(crate) fn allocate(
        &mut self,
        location: AbsCellKey,
        entry: FormulaEntry,
    ) -> Option<FormulaId> {
        let id = if let Some(id) = self.free_head {
            self.reuse_slot_family(id, location, entry)?
        } else {
            self.grow_slot_family(location, entry)?
        };
        self.save_nothing_of(id);

        // A new or reused slot has no flag bits: retiring a slot clears them.
        if let Some(entry) = self.get(id) {
            let (volatile, subtotal) = (entry.volatile(), entry.calls_subtotal());
            if volatile {
                self.volatile.insert(id);
            }
            if subtotal {
                self.subtotals.insert(id);
            }
        }
        self.track_references(id);
        Some(id)
    }

    fn reuse_slot_family(
        &mut self,
        id: FormulaId,
        location: AbsCellKey,
        entry: FormulaEntry,
    ) -> Option<FormulaId> {
        let index = id.index();
        let location_slot = self.locations.get_mut(index)?;
        let entry_slot = self
            .entries
            .get_mut(index.div_euclid(SLOT_PAGE_LEN))?
            .get_mut(index % SLOT_PAGE_LEN)?;
        let FormulaSlot::Vacant(next) = entry_slot else {
            return None;
        };
        self.free_head = (*next != NO_FREE_SLOT).then_some(FormulaId(*next));
        *location_slot = location;
        *entry_slot = FormulaSlot::Occupied(entry);
        Some(id)
    }

    /// Loading grows the store by one slot per new formula.
    #[inline(never)]
    fn grow_slot_family(&mut self, location: AbsCellKey, entry: FormulaEntry) -> Option<FormulaId> {
        let index = self.locations.len();
        let id = u32::try_from(index).ok()?;
        if id == NO_FREE_SLOT {
            return None;
        }

        if index.is_multiple_of(SLOT_PAGE_LEN) {
            if self.entries.capacity() == 0 {
                self.entries.reserve_exact(MIN_SLOT_GROWTH);
            }

            // A small workbook grows its only page entry by entry. A workbook
            // that filled a page reserves each later page once, so loading
            // does not move entries through repeated page growth.
            let capacity = if self.entries.is_empty() {
                MIN_SLOT_GROWTH
            } else {
                SLOT_PAGE_LEN
            };
            self.entries.push(Vec::with_capacity(capacity));
        }

        let page = self.entries.last_mut()?;
        page.push(FormulaSlot::Occupied(entry));
        if index == self.locations.capacity() {
            self.locations
                .reserve_exact(location_capacity_after(index) - index);
        }
        self.locations.push(location);
        Some(FormulaId(id))
    }

    /// Return the old source so the graph can own its previous read set.
    pub(crate) fn replace(&mut self, id: FormulaId, entry: FormulaEntry) -> Option<FormulaEntry> {
        self.save(id);
        let previous = std::mem::replace(self.slot_mut(id)?, FormulaSlot::Occupied(entry));
        self.track(id);
        match previous {
            FormulaSlot::Occupied(entry) => Some(entry),
            FormulaSlot::Vacant(_) => None,
        }
    }

    /// Delay reuse until pending graph edits own the removed source's reads.
    #[inline(never)]
    pub(crate) fn retire(&mut self, id: FormulaId) -> Option<FormulaEntry> {
        self.save(id);
        let retired_head = self.retired_head.map_or(NO_FREE_SLOT, |head| head.0);
        let slot = self.slot_mut(id)?;
        if matches!(slot, FormulaSlot::Vacant(_)) {
            return None;
        }
        let previous = std::mem::replace(slot, FormulaSlot::Vacant(retired_head));
        self.track(id);
        self.retired_head = Some(id);
        self.retired_tail.get_or_insert(id);
        match previous {
            FormulaSlot::Occupied(entry) => Some(entry),
            FormulaSlot::Vacant(_) => None,
        }
    }

    /// Join the retired chain to the free chain without a heap worklist.
    pub(crate) fn release_retired(&mut self) {
        let Some(tail) = self.retired_tail else {
            return;
        };
        let free_head = self.free_head.map_or(NO_FREE_SLOT, |head| head.0);
        let Some(FormulaSlot::Vacant(next)) = self.slot_mut(tail) else {
            return;
        };
        *next = free_head;
        self.free_head = self.retired_head.take();
        self.retired_tail = None;
    }

    /// Structural edits move the address while keeping dependency identity.
    pub(crate) fn relocate(&mut self, id: FormulaId, location: AbsCellKey) {
        if let Some(slot) = self.locations.get_mut(id.index()) {
            *slot = location;
        }
    }

    /// Whether any formula calls a volatile function, including the runtime
    /// references `OFFSET` and `INDIRECT`.
    pub(crate) const fn has_volatile(&self) -> bool {
        !self.volatile.is_empty()
    }

    /// Whether any formula calls SUBTOTAL or AGGREGATE.
    pub(crate) const fn has_subtotals(&self) -> bool {
        !self.subtotals.is_empty()
    }

    /// Select edit-barrier seeds without walking the formula syntax tree.
    pub(crate) fn is_volatile(&self, id: FormulaId) -> bool {
        self.volatile.contains(id)
    }

    /// Select hidden-row dependents without scanning unrelated formulas.
    pub(crate) fn is_subtotal(&self, id: FormulaId) -> bool {
        self.subtotals.contains(id)
    }

    /// Enumerate volatile sources on one sheet for the edit barrier.
    pub(crate) fn volatile_keys(
        &self,
        sheet: Option<SheetHandle>,
    ) -> impl Iterator<Item = CellKey> + '_ {
        FormulaFlagKeys {
            ids: self.volatile.bit_ids(),
            locations: &self.locations,
            sheet,
        }
    }

    /// Enumerate SUBTOTAL sources when row visibility changes.
    pub(crate) fn subtotal_keys(
        &self,
        sheet: Option<SheetHandle>,
    ) -> impl Iterator<Item = CellKey> + '_ {
        FormulaFlagKeys {
            ids: self.subtotals.bit_ids(),
            locations: &self.locations,
            sheet,
        }
    }

    /// The formulas that call GETPIVOTDATA, with their cells.
    pub(crate) fn pivot_readers(&self) -> impl Iterator<Item = (AbsCellKey, &FormulaEntry)> + '_ {
        self.references
            .iter()
            .flat_map(|index| index.pivot_readers.ids())
            .filter_map(|id| Some((self.location(id)?, self.get(id)?)))
    }

    /// Include page tables and vacant capacity in the formula owner's bytes.
    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let formulas = stats.owner_mut(FORMULAS);
        formulas.add_vec::<AbsCellKey>(self.locations.len(), self.locations.capacity());
        formulas.add_vec::<Vec<FormulaSlot>>(self.entries.len(), self.entries.capacity());
        self.volatile.add_memory_stats(formulas);
        self.subtotals.add_memory_stats(formulas);
        if let Some(index) = &self.references {
            index.add_memory_stats(formulas);
        }
        for page in &self.entries {
            formulas.add_vec::<FormulaSlot>(page.len(), page.capacity());
        }
        for slot in self.entries.iter().flatten() {
            if let FormulaSlot::Occupied(entry) = slot {
                entry.heap_memory_stats(formulas);
            }
        }
    }
}

/// `names` without repeats, in first-seen order. A formula names few
/// sheets, so a scan drops repeats; sorting strings would add a sort to the
/// engine for this alone.
fn unique_names(names: Vec<String>) -> Vec<String> {
    let mut unique: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        if !unique.contains(&name) {
            unique.push(name);
        }
    }
    unique
}

/// A value for some formulas. Ids are dense, so a list of places finds one
/// without a hash table for each type of value.
#[derive(Default)]
pub(crate) struct FormulaMap<T> {
    /// By the index of an id: one more than its place in `entries`, or 0.
    places: Vec<usize>,
    entries: Vec<(FormulaId, T)>,
}

impl<T> FormulaMap<T> {
    pub(crate) fn get(&self, id: FormulaId) -> Option<&T> {
        let place = self.places.get(id.index())?.checked_sub(1)?;
        self.entries.get(place).map(|(_, value)| value)
    }

    /// The value of `id`, which is `value` when it had none.
    pub(crate) fn get_or_insert(&mut self, id: FormulaId, value: T) -> &mut T {
        if self.places.len() <= id.index() {
            self.places.resize(id.index() + 1, 0);
        }
        let place = &mut self.places[id.index()];
        if *place == 0 {
            self.entries.push((id, value));
            *place = self.entries.len();
        }
        &mut self.entries[*place - 1].1
    }

    /// In the order they were inserted.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &(FormulaId, T)> {
        self.entries.iter()
    }
}

/// The selected ids are also the queue, so each formula enters the pass once.
#[derive(Default)]
pub(crate) struct FormulaWork {
    bits: FormulaBits,
    ids: Vec<FormulaId>,
}

impl FormulaWork {
    /// Select formula addresses; the dirty walk expands literal source seeds.
    pub(crate) fn select(&mut self, sheets: &[crate::sheet::SheetData], key: AbsCellKey) {
        if let Some(id) = sheets
            .get(key.sheet.index())
            .and_then(|sheet| sheet.formulas.id(key.local()))
        {
            self.insert(id);
        }
    }

    /// Keep selection and queue insertion as one operation.
    pub(crate) fn insert(&mut self, id: FormulaId) -> bool {
        if !self.bits.insert(id) {
            return false;
        }
        if self.ids.capacity() == 0 {
            self.ids.reserve_exact(MIN_SLOT_GROWTH);
        }
        self.ids.push(id);
        true
    }

    /// References can test whether a formula belongs to this pass.
    #[inline]
    pub(crate) fn contains(&self, id: FormulaId) -> bool {
        self.bits.contains(id)
    }

    /// Count selected formulas for result reservation and circular passes.
    pub(crate) const fn len(&self) -> usize {
        self.ids.len()
    }

    /// Empty selection lets unrelated edits skip evaluation.
    pub(crate) const fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Queue cursors remain valid while new readers append to the worklist.
    pub(crate) fn id_at(&self, offset: usize) -> Option<FormulaId> {
        self.ids.get(offset).copied()
    }

    /// Visit selected ids without a coordinate-to-id lookup.
    pub(crate) fn ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.ids.iter().copied()
    }

    /// Translate addresses only for operations that still use coordinates.
    pub(crate) fn keys<'a>(
        &'a self,
        slots: &'a FormulaStore,
    ) -> impl Iterator<Item = AbsCellKey> + 'a {
        self.ids.iter().filter_map(|&id| slots.location(id))
    }

    pub(crate) fn clear(&mut self) {
        if self.ids.len() < self.bits.words.len() {
            for &id in &self.ids {
                self.bits.remove(id);
            }
        } else {
            self.bits.words.fill(0);
            self.bits.count = 0;
        }
        self.ids.clear();

        // Wide passes must not pin their queue; small edits reuse one id page.
        if self.ids.capacity() > SLOT_PAGE_LEN {
            self.ids = Vec::new();
        }
    }

    const fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        self.bits.add_memory_stats(stats);
        stats.add_vec::<FormulaId>(self.ids.len(), self.ids.capacity());
    }
}

impl Extend<FormulaId> for FormulaWork {
    fn extend<Ids: IntoIterator<Item = FormulaId>>(&mut self, ids: Ids) {
        for id in ids {
            self.insert(id);
        }
    }
}

impl IntoIterator for FormulaWork {
    type Item = FormulaId;
    type IntoIter = std::vec::IntoIter<FormulaId>;

    fn into_iter(self) -> Self::IntoIter {
        self.ids.into_iter()
    }
}

/// Pass-scoped evaluation state. Results are not kept here: the pass writes
/// each formula's result to its cell and marks it settled, and readers read
/// it from storage. In an iterating pass, results that a loop can still change
/// wait in `pulled` until its first formula has finished.
#[derive(Default)]
pub(crate) struct FormulaResults {
    /// Formulas whose result this pass has written to storage.
    settled: FormulaBits,
    /// Results not yet written, at most the formulas pulled during one
    /// top-level evaluation plus the circular ones of an iterating pass.
    pulled: Vec<(FormulaId, EvalResult)>,
    pulled_bits: FormulaBits,
    /// Each formula after those it reads.
    pub(crate) order: Vec<FormulaId>,
    /// On or behind a circular reference, and not written yet.
    pub(crate) circular: Vec<FormulaId>,
    /// Whether the formulas of the pass and all spills are known, and no loop
    /// iterates: a settled result then stays as it is.
    has_final_inputs: bool,
    /// Whether `order` and `circular` list the formulas of the pass.
    pub(crate) ordered: bool,
    work: FormulaWork,
    /// Formulas that started and have no result yet, so reading one closes a
    /// loop.
    pub(crate) visiting: FormulaBits,
    pub(crate) unfinished: crate::eval::UnfinishedFormulas,
    /// Set while spills run in waves.
    pub(crate) waves: Option<Box<crate::eval::Waves>>,
    range_sums: RangeSums,
    lookups: crate::eval::LookupStates,
    /// Pass state most passes never use. Boxed and created on first use, so
    /// the workspace the store keeps between passes grows by one pointer, and
    /// dropped with the pass.
    scratch: Option<Box<PassScratch>>,
}

/// The pass state [`FormulaResults`] keeps behind one pointer.
#[derive(Default)]
struct PassScratch {
    /// LET slot values and resolved bindings.
    let_frame: crate::eval::LetFrame,
    regexes: PassRegexes,
    /// LAMBDA parameter values of the calls in progress.
    call_frame: crate::eval::analysis::lambda::CallFrame,
    /// Sorted numbers of the literal ranges LARGE, SMALL and RANK.EQ share.
    ordered_ranges: crate::eval::OrderedRanges,
    /// The results of ranges with formulas.
    settled_ranges: crate::eval::SettledStore,
    remembered_lists: crate::eval::RememberedLists,
}

/// Compiled regex programs one pass keeps at once. Formulas that alternate
/// between a few patterns still share their programs, while a pass holds at
/// most this many of them.
const PASS_REGEX_CAPACITY: usize = 4;

/// The regex patterns this pass compiled, with their case modes. A new
/// pattern replaces the oldest entry; the whole table is dropped when the
/// pass ends.
#[derive(Default)]
struct PassRegexes {
    entries: [Option<PassRegex>; PASS_REGEX_CAPACITY],
    /// The entry the next new pattern replaces.
    next: usize,
    extra_steps: crate::eval::regex_patterns::ExtraSteps,
}

struct PassRegex {
    pattern: String,
    insensitive: bool,
    regex: std::rc::Rc<crate::regular_expression::Program>,
}

/// The sums of single-range `SUM` formulas in one pass, by range group id.
/// Formulas over the same literal-only range read one ordered scan, so each
/// gets the same additions in the same order. A range with formula or spill
/// cells is not kept: its values can change within the pass.
///
/// `slots` maps a group to its entry and is valid only where `sums` holds that
/// group, so a pass clears only `sums`.
#[derive(Default)]
struct RangeSums {
    slots: Vec<u32>,
    sums: Vec<GroupSum>,
    /// The last shared sum read or stored. Readers of one range usually
    /// evaluate in a row, so they skip the group lookup.
    last: Option<RangeSum>,
}

#[derive(Clone, Copy)]
struct GroupSum {
    group: u32,
    sum: FormulaResult<f64>,
}

#[derive(Clone, Copy)]
struct RangeSum {
    range: CellRange,
    sum: FormulaResult<f64>,
}

impl RangeSums {
    fn get(&self, group: usize) -> Option<Result<f64, FormulaError>> {
        let slot = *self.slots.get(group)? as usize;
        self.sums
            .get(slot)
            .filter(|stored| stored.group as usize == group)
            .map(|stored| stored.sum)
    }

    fn insert(&mut self, group: usize, groups: usize, sum: Result<f64, FormulaError>) {
        if self.slots.len() != groups {
            self.slots.resize(groups, 0);
            self.slots.shrink_to_fit();
        }
        let Some(slot) = self.slots.get_mut(group) else {
            return;
        };
        *slot = self.sums.len() as u32;
        self.sums.push(GroupSum {
            group: group as u32,
            sum,
        });
    }
}

impl FormulaResults {
    /// Out of line, so its many callers share one copy.
    #[inline(never)]
    pub(crate) fn waves(&mut self) -> &mut crate::eval::Waves {
        self.waves.get_or_insert_default()
    }

    /// Reuse cleared work storage, never values from a previous pass.
    pub(crate) fn take_work(&mut self) -> FormulaWork {
        std::mem::take(&mut self.work)
    }

    /// Whether this pass has a result for `id`, stored or pulled.
    #[inline]
    pub(crate) fn has(&self, id: FormulaId) -> bool {
        self.settled.contains(id) || self.pulled_bits.contains(id)
    }

    /// Whether `id`'s result for this pass is in storage.
    #[inline]
    pub(crate) fn is_settled(&self, id: FormulaId) -> bool {
        self.settled.contains(id)
    }

    /// Records that `id`'s result for this pass is in storage.
    #[inline]
    pub(crate) fn settle(&mut self, id: FormulaId) {
        self.settled.insert(id);
    }

    /// Whether what formulas read can no longer change once it is settled.
    pub(crate) const fn has_final_inputs(&self) -> bool {
        self.has_final_inputs
    }

    /// Starts or ends a time in which nothing changes that formulas read, but
    /// for formulas that are not settled yet. No settled range outlives it.
    pub(crate) fn set_final_inputs(&mut self, is_final: bool) {
        self.has_final_inputs = is_final;
        if let Some(scratch) = &mut self.scratch {
            scratch.remembered_lists.clear();
        }
        self.drop_settled_ranges();
    }

    fn drop_settled_ranges(&mut self) {
        let Some(scratch) = &mut self.scratch else {
            return;
        };
        if !scratch.settled_ranges.is_empty() {
            scratch.settled_ranges.clear();
            scratch.remembered_lists.clear();
            self.lookups.clear();
        }
    }

    /// Settled ranges hold only settled results, so they go with one, and so do
    /// the searches that rest on them.
    fn forget_settled(&mut self, id: FormulaId) {
        if self.settled.remove(id) {
            self.drop_settled_ranges();
        }
    }

    /// Forgets `id`'s result for this pass, so it is evaluated again.
    pub(crate) fn unsettle(&mut self, id: FormulaId) {
        self.forget_settled(id);
        if self.pulled_bits.remove(id) {
            self.pulled.retain(|&(pulled, _)| pulled != id);
        }
    }

    /// A result waiting to be written. The list is short, so a linear search
    /// finds it.
    #[inline]
    pub(crate) fn pulled(&self, id: FormulaId) -> Option<&EvalResult> {
        if !self.pulled_bits.contains(id) {
            return None;
        }
        self.pulled
            .iter()
            .rev()
            .find(|&&(pulled, _)| pulled == id)
            .map(|(_, value)| value)
    }

    /// Iterative calculation updates a pulled result in place.
    pub(crate) fn pulled_mut(&mut self, id: FormulaId) -> Option<&mut EvalResult> {
        if !self.pulled_bits.contains(id) {
            return None;
        }
        self.pulled
            .iter_mut()
            .rev()
            .find(|(pulled, _)| *pulled == id)
            .map(|(_, value)| value)
    }

    /// Keeps `id`'s result until the pass writes it to storage. Only runtime
    /// pulls, iteration and spill anchors use it, so it stays out of line.
    #[inline(never)]
    pub(crate) fn pull(&mut self, id: FormulaId, value: EvalResult) {
        self.forget_settled(id);
        if self.pulled_bits.insert(id) {
            self.pulled.push((id, value));
        } else if let Some(current) = self.pulled_mut(id) {
            *current = value;
        } else {
            // Unreached: `pulled_bits` and `pulled` hold the same ids, so a
            // set bit always finds its entry.
        }
    }

    /// Takes one waiting result for the pass to write. The order is not kept:
    /// `swap_remove` moves the newest result to the front.
    pub(crate) fn pop_pulled(&mut self) -> Option<(FormulaId, EvalResult)> {
        if self.pulled.is_empty() {
            return None;
        }
        let (id, value) = self.pulled.swap_remove(0);
        self.pulled_bits.remove(id);
        Some((id, value))
    }

    pub(crate) const fn pulled_count(&self) -> usize {
        self.pulled.len()
    }

    /// The formulas whose results came to wait after the first `count`.
    pub(crate) fn pulled_since(&self, count: usize) -> Vec<FormulaId> {
        self.pulled.iter().skip(count).map(|&(id, _)| id).collect()
    }

    /// Whether any result waits to be written.
    #[inline]
    pub(crate) const fn has_pulled(&self) -> bool {
        !self.pulled.is_empty()
    }

    /// The shared sum of `range` when it was the last range shared.
    #[inline]
    pub(crate) fn last_range_sum(&self, range: CellRange) -> Option<Result<f64, FormulaError>> {
        self.range_sums
            .last
            .filter(|last| last.range == range)
            .map(|last| last.sum)
    }

    /// The shared sum of range group `group` in this pass, which becomes the
    /// last shared range.
    pub(crate) fn range_sum(
        &mut self,
        range: CellRange,
        group: usize,
    ) -> Option<Result<f64, FormulaError>> {
        let sum = self.range_sums.get(group)?;
        self.range_sums.last = Some(RangeSum { range, sum });
        Some(sum)
    }

    /// Shares the sum of a literal-only range group for the rest of the pass;
    /// `groups` is the index's group count.
    pub(crate) fn share_range_sum(
        &mut self,
        range: CellRange,
        group: usize,
        groups: usize,
        sum: Result<f64, FormulaError>,
    ) {
        self.range_sums.insert(group, groups, sum);
        self.range_sums.last = Some(RangeSum { range, sum });
    }

    /// Counts a search of `list`, and gives its search state once it is searched
    /// so often that an index pays off. An index over `settled` values counts
    /// towards their limit; without room there is none.
    pub(crate) fn list_index(
        &mut self,
        (list, part): (KnownList, crate::eval::ListPart),
        settled: Option<usize>,
    ) -> Option<&crate::eval::SearchState> {
        let scratch = self.scratch.get_or_insert_with(Box::default);
        let state = match list {
            KnownList::Shared(group, groups) => self.lookups.get(group, groups, part),
            KnownList::Alone(range) => scratch.remembered_lists.get(range, part)?,
        };
        if !state.counts_to_index() {
            return None;
        }
        let needed = settled.map_or(0, |entries| entries * crate::eval::INDEX_ENTRY_BYTES);
        if *state.index_bytes() < needed {
            if !scratch.settled_ranges.charge(needed) {
                return None;
            }
            *state.index_bytes() = needed;
        }
        Some(&state.search)
    }

    /// What the pass knows about a part of `list`. `None` when it no longer
    /// remembers a range that one formula reads.
    pub(crate) fn list_state(
        &mut self,
        list: KnownList,
        part: crate::eval::ListPart,
    ) -> Option<&mut crate::eval::LookupRangeState> {
        match list {
            KnownList::Shared(group, groups) => Some(self.lookups.get(group, groups, part)),
            KnownList::Alone(range) => {
                let scratch = self.scratch.as_deref_mut()?;
                scratch.remembered_lists.get(range, part)
            }
        }
    }

    /// Remembers a range that one formula reads. Gives whether the pass has just
    /// read a range with the same start.
    pub(crate) fn remember_list(&mut self, range: CellRange) -> bool {
        let scratch = self.scratch.get_or_insert_with(Box::default);
        let (is_repeated, freed) = scratch.remembered_lists.remember(range);
        scratch.settled_ranges.give_back(freed);
        is_repeated
    }

    pub(crate) fn settled_store(&mut self) -> &mut crate::eval::SettledStore {
        &mut self.scratch.get_or_insert_with(Box::default).settled_ranges
    }

    /// The sorted numbers this pass keeps for range group `group`.
    pub(crate) fn ordered_range(&self, group: usize) -> Option<crate::eval::OrderedRange> {
        self.scratch.as_deref()?.ordered_ranges.get(group)
    }

    /// Keeps the sorted numbers of range group `group` for the rest of the
    /// pass; `groups` is the index's group count.
    pub(crate) fn share_ordered_range(
        &mut self,
        group: usize,
        groups: usize,
        sorted: crate::eval::OrderedRange,
    ) {
        self.scratch
            .get_or_insert_with(Box::default)
            .ordered_ranges
            .insert(group, groups, sorted);
    }

    /// The program this pass compiled for exactly `pattern` in this case mode.
    pub(crate) fn pass_regex(
        &self,
        pattern: &str,
        insensitive: bool,
    ) -> Option<std::rc::Rc<crate::regular_expression::Program>> {
        self.scratch
            .as_ref()?
            .regexes
            .entries
            .iter()
            .flatten()
            .find(|entry| entry.insensitive == insensitive && entry.pattern == pattern)
            .map(|entry| std::rc::Rc::clone(&entry.regex))
    }

    /// Keeps `regex` for later formulas of this pass that use the same
    /// pattern, in place of the oldest program when the table is full.
    pub(crate) fn share_regex(
        &mut self,
        pattern: &str,
        insensitive: bool,
        regex: std::rc::Rc<crate::regular_expression::Program>,
    ) {
        let table = &mut self.scratch.get_or_insert_with(Box::default).regexes;
        table.entries[table.next] = Some(PassRegex {
            pattern: pattern.to_owned(),
            insensitive,
            regex,
        });
        table.next = (table.next + 1) % PASS_REGEX_CAPACITY;
    }

    pub(crate) fn extra_regex_steps(&mut self) -> &mut crate::eval::regex_patterns::ExtraSteps {
        &mut self
            .scratch
            .get_or_insert_with(Box::default)
            .regexes
            .extra_steps
    }

    /// The LET slot frame of this pass, once a LET has created it.
    pub(crate) fn let_frame(&self) -> Option<&crate::eval::LetFrame> {
        self.scratch.as_deref().map(|scratch| &scratch.let_frame)
    }

    /// Where the slots of the expanded LET being evaluated start.
    pub(crate) fn let_base(&self) -> usize {
        self.let_frame()
            .map_or(0, crate::eval::LetFrame::expanded_base)
    }

    /// The call that binds a LET name used `lambdas` LAMBDAs inside its LET.
    pub(crate) fn let_owner(&self, lambdas: u16) -> crate::eval::CallId {
        self.call_frame()
            .map(|calls| calls.enclosing_call(lambdas))
            .unwrap_or_default()
    }

    pub(crate) fn kept_let_binding_mut(
        &mut self,
        slot: u32,
        owner: crate::eval::CallId,
    ) -> Option<&mut crate::eval::KeptBinding> {
        let scratch = self.scratch.as_deref_mut()?;
        let is_running = |call| scratch.call_frame.is_running(call);
        scratch.let_frame.kept_mut(slot, owner, is_running)
    }

    /// The LET slot frame of this pass to update, once a LET has created it.
    pub(crate) fn existing_let_frame_mut(&mut self) -> Option<&mut crate::eval::LetFrame> {
        self.scratch
            .as_deref_mut()
            .map(|scratch| &mut scratch.let_frame)
    }

    /// The LET slot frame of this pass, created on first use.
    pub(crate) fn let_frame_mut(&mut self) -> &mut crate::eval::LetFrame {
        &mut self.scratch.get_or_insert_with(Box::default).let_frame
    }

    /// The LAMBDA call frame of this pass, once a call has created it.
    pub(crate) fn call_frame(&self) -> Option<&crate::eval::analysis::lambda::CallFrame> {
        self.scratch.as_deref().map(|scratch| &scratch.call_frame)
    }

    /// The LAMBDA call frame of this pass to update, once a call has created it.
    pub(crate) fn existing_call_frame_mut(
        &mut self,
    ) -> Option<&mut crate::eval::analysis::lambda::CallFrame> {
        self.scratch
            .as_deref_mut()
            .map(|scratch| &mut scratch.call_frame)
    }

    /// The LAMBDA call frame of this pass, created on first use.
    pub(crate) fn call_frame_mut(&mut self) -> &mut crate::eval::analysis::lambda::CallFrame {
        &mut self.scratch.get_or_insert_with(Box::default).call_frame
    }

    /// Clears this pass's pulled results and any bits left set. A finished
    /// pass has already cleared its own settled bits, so a small edit does
    /// not touch every word.
    #[inline(never)]
    pub(crate) fn clear(&mut self) {
        for &(id, _) in &self.pulled {
            self.pulled_bits.remove(id);
        }
        self.pulled.clear();
        self.settled.clear_all();
        self.visiting.clear_all();
        self.pulled_bits.clear_all();
        self.order.clear();
        self.circular.clear();
        self.ordered = false;
        self.has_final_inputs = false;
        self.range_sums.sums.clear();
        self.range_sums.last = None;
        self.lookups.clear();
        self.scratch = None;
    }

    /// Release wide result buffers before saving the cleared primary work space.
    pub(crate) fn finish(&mut self, mut work: FormulaWork) {
        // Settled formulas are selected ones, so the selection clears them.
        for id in work.ids() {
            self.settled.remove(id);
        }
        self.clear();

        // Small edits reuse one page of empty buffers instead of two
        // allocations per pass; wide passes must not pin their size.
        if self.pulled.capacity() > SLOT_PAGE_LEN {
            self.pulled = Vec::new();
        }
        // A medium pass reuses its order list; a wide one must not pin it.
        if self.order.capacity() > RETAINED_ORDER_CAPACITY {
            self.order = Vec::new();
        }
        if self.circular.capacity() > SLOT_PAGE_LEN {
            self.circular = Vec::new();
        }
        if self.range_sums.sums.capacity() > SLOT_PAGE_LEN {
            self.range_sums.sums = Vec::new();
        }
        self.lookups.release();

        // Reuse primary pass storage, never formula values or selected ids.
        work.clear();
        self.work = work;
    }

    /// Count buffers here; the store accounts for this workspace's boxed header.
    pub(crate) fn add_memory_stats(&self, stats: &mut StoreMemoryStats) {
        let formulas = stats.owner_mut(FORMULAS);
        self.settled.add_memory_stats(formulas);
        self.pulled_bits.add_memory_stats(formulas);
        formulas.add_vec::<(FormulaId, EvalResult)>(self.pulled.len(), self.pulled.capacity());
        formulas.add_vec::<FormulaId>(self.order.len(), self.order.capacity());
        formulas.add_vec::<FormulaId>(self.circular.len(), self.circular.capacity());
        self.visiting.add_memory_stats(formulas);
        self.work.add_memory_stats(formulas);
        self.lookups.add_memory_stats(formulas);

        if let Some(scratch) = &self.scratch {
            scratch.settled_ranges.add_memory_stats(formulas);
            scratch.remembered_lists.add_memory_stats(formulas);
        }
        if let Some(frame) = self.let_frame() {
            frame.add_memory_stats(formulas);
        }
        if let Some(frame) = self.call_frame() {
            frame.add_memory_stats(formulas);
        }
        formulas.add_vec::<u32>(
            self.range_sums.slots.len(),
            self.range_sums.slots.capacity(),
        );
        formulas.add_vec::<GroupSum>(self.range_sums.sums.len(), self.range_sums.sums.capacity());
    }
}
