//! What one pass knows about the lists its lookups search.

use std::cell::OnceCell;

use super::ListPart;
use super::SearchState;
use super::StorageRange;
use crate::types::CellRange;
use crate::types::FormulaResult;

/// The search of a list in one pass that builds an index over it: sorting the
/// hashes of a list costs a few plain searches. Running ranges, such as
/// `A$1:A5`, make a list in every row, each searched once or twice. An index for
/// each would take memory with the square of the rows.
const INDEXED_SEARCH: u32 = 8;

/// Search states per range group: one for each part.
const LIST_PARTS: usize = 3;

/// How a pass finds what it knows about a range.
#[derive(Clone, Copy)]
pub(crate) enum KnownList {
    /// A range several formulas read: its group and the number of groups.
    Shared(usize, usize),
    /// A range one formula reads, which can still search it many times.
    Alone(CellRange),
}

/// The ranges of [`KnownList::Alone`] a pass remembers: enough for one formula
/// with a second lookup in case the first finds nothing.
const REMEMBERED_LISTS: usize = 4;

struct RememberedList {
    range: CellRange,
    parts: [LookupRangeState; LIST_PARTS],
}

/// What a pass knows about the last ranges that one formula reads.
#[derive(Default)]
pub(crate) struct RememberedLists {
    lists: Vec<RememberedList>,
    /// The list that the next one replaces.
    oldest: usize,
}

/// The search states of one pass, by range group and list part. `slots` maps
/// a key to its state and is valid only where `states` holds that key, so a
/// pass clears only `states`.
#[derive(Default)]
pub(crate) struct LookupStates {
    slots: Vec<u32>,
    states: Vec<(u32, LookupRangeState)>,
}

/// What one pass knows about a lookup range: its storage check and the
/// search state of its list.
#[derive(Default)]
pub(crate) struct LookupRangeState {
    pub(super) source: Option<FormulaResult<Option<StorageRange>>>,
    pub(crate) search: SearchState,
    /// The bytes counted for an index over settled values.
    index_bytes: usize,
    /// How often this pass has searched the list, up to [`INDEXED_SEARCH`].
    searches: u32,
}

impl LookupRangeState {
    /// Counts a search, and gives whether it uses an index.
    pub(crate) fn counts_to_index(&mut self) -> bool {
        self.searches = INDEXED_SEARCH.min(self.searches + 1);
        self.searches == INDEXED_SEARCH
    }

    pub(crate) const fn index_bytes(&mut self) -> &mut usize {
        &mut self.index_bytes
    }

    fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        let indexes = [&self.search.equal, &self.search.letters];
        for index in indexes.into_iter().filter_map(OnceCell::get) {
            index.add_memory_stats(stats);
        }
    }
}

impl RememberedLists {
    /// What the pass knows about a part of `range`, if it still remembers it.
    pub(crate) fn get(
        &mut self,
        range: CellRange,
        part: ListPart,
    ) -> Option<&mut LookupRangeState> {
        let list = self.lists.iter_mut().find(|known| known.range == range)?;
        Some(&mut list.parts[part as usize])
    }

    /// Remembers `range`. Gives whether the pass has just read a range with the
    /// same first row and columns, and the index bytes of a list this replaces.
    pub(crate) fn remember(&mut self, range: CellRange) -> (bool, usize) {
        let has_same_start = |known: &RememberedList| {
            let CellRange { row_end, .. } = range;
            CellRange {
                row_end,
                ..known.range
            } == range
        };
        let is_repeated = self.lists.iter().any(has_same_start);
        if self.lists.iter().any(|known| known.range == range) {
            return (is_repeated, 0);
        }

        let list = RememberedList {
            range,
            parts: Default::default(),
        };
        let Some(replaced) = self.lists.get_mut(self.oldest) else {
            self.lists.push(list);
            self.oldest = self.lists.len() % REMEMBERED_LISTS;
            return (is_repeated, 0);
        };
        let old = std::mem::replace(replaced, list);
        self.oldest = (self.oldest + 1) % REMEMBERED_LISTS;
        let freed = old.parts.iter().map(|known| known.index_bytes).sum();
        (is_repeated, freed)
    }

    pub(crate) fn clear(&mut self) {
        self.lists.clear();
        self.oldest = 0;
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<RememberedList>(self.lists.len(), self.lists.capacity());
        for state in self.lists.iter().flat_map(|list| &list.parts) {
            state.add_memory_stats(stats);
        }
    }
}

impl LookupStates {
    /// The state of `group` and `part`, created on first use. `groups` is
    /// the index's group count.
    pub(crate) fn get(
        &mut self,
        group: usize,
        groups: usize,
        part: ListPart,
    ) -> &mut LookupRangeState {
        let key = group * LIST_PARTS + part as usize;
        let slots = groups * LIST_PARTS;
        if self.slots.len() != slots {
            self.slots.resize(slots, 0);
            self.slots.shrink_to_fit();
        }

        let slot = self.slots[key] as usize;
        if self
            .states
            .get(slot)
            .is_none_or(|(stored, _)| *stored as usize != key)
        {
            self.slots[key] = self.states.len() as u32;
            self.states.push((key as u32, LookupRangeState::default()));
        }
        let slot = self.slots[key] as usize;
        &mut self.states[slot].1
    }

    /// Drops this pass's states; the slot array stays for the next pass.
    pub(crate) fn clear(&mut self) {
        self.states.clear();
    }

    /// Frees the state list's capacity after a wide pass. [`Self::clear`]
    /// keeps it.
    pub(crate) fn release(&mut self) {
        self.states = Vec::new();
    }

    pub(crate) fn add_memory_stats(&self, stats: &mut crate::memory::MemoryOwnerStats) {
        stats.add_vec::<u32>(self.slots.len(), self.slots.capacity());
        stats.add_vec::<(u32, LookupRangeState)>(self.states.len(), self.states.capacity());
        for (_, state) in &self.states {
            state.add_memory_stats(stats);
        }
    }
}
