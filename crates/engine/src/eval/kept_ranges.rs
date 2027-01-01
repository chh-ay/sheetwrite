//! What a pass keeps about the ranges that it has read, for their next reader.
//!
//! Nothing kept outlives a change of its range. Two things change a cell within a
//! pass: a spill writes or empties it, and a formula's result is taken back.
//! [`KeptRanges::of`] is the only way to the stores. It takes the range that a reader
//! asks about, and first drops what a spill has changed. A new kind of kept value
//! belongs into [`RangeStores`], and obeys without knowing of it.

use super::lookup::SearchState;
use super::lookup::{KnownList, ListPart, LookupRangeState, LookupStates, RememberedLists};
use super::rectangles::GrowingRectangles;
use super::settled_columns::{SettledStore, INDEX_ENTRY_BYTES};
use super::statistic_args::{OrderedRange, OrderedRanges};
use super::SpillPass;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula_slots::SLOT_PAGE_LEN;
use crate::types::{CellRange, FormulaResult};
use rustc_hash::FxHashSet;

#[derive(Default)]
pub(crate) struct KeptRanges {
    stores: RangeStores,
    /// The ranges that `stores` may know. Only a pass with spills notes them.
    noted: Option<Box<NotedRanges>>,
}

#[derive(Default)]
struct NotedRanges {
    known: FxHashSet<CellRange>,
    areas: GrowingRectangles<()>,
}

/// Everything that a pass keeps about ranges.
#[derive(Default)]
pub(crate) struct RangeStores {
    sums: RangeSums,
    lookups: LookupStates,
    /// Boxed, because most passes never use it.
    rare: Option<Box<RareStores>>,
}

#[derive(Default)]
struct RareStores {
    /// Sorted numbers of the literal ranges LARGE, SMALL and RANK.EQ share.
    ordered: OrderedRanges,
    /// The results of ranges with formulas.
    settled: SettledStore,
    remembered: RememberedLists,
}

impl KeptRanges {
    /// The stores for a reader of `range`, in a pass with `spills`.
    #[inline]
    pub(crate) fn of(
        &mut self,
        range: CellRange,
        spills: Option<&mut SpillPass>,
    ) -> &mut RangeStores {
        if let Some(spill_pass) = spills {
            self.drop_written(spill_pass);
            let noted = self.noted.get_or_insert_default();
            if noted.known.insert(range) {
                noted.areas.push(range, ());
            }
        }
        &mut self.stores
    }

    /// Drops everything, if a spill has changed a cell of a noted range since the
    /// last call. Asks once for each area that a spill wrote.
    #[inline(never)]
    pub(crate) fn drop_written(&mut self, spill_pass: &mut SpillPass) {
        let written = std::mem::take(&mut spill_pass.written);
        let Some(noted) = &mut self.noted else {
            return;
        };
        let is_known = |area| noted.areas.all_meeting(area).next().is_some();
        if written.into_iter().any(is_known) {
            self.clear();
        }
    }

    /// Drops what rests on results of formulas: one was taken back.
    pub(crate) fn drop_results(&mut self) {
        let Some(rare) = &mut self.stores.rare else {
            return;
        };
        if !rare.settled.is_empty() {
            rare.settled.clear();
            rare.remembered.clear();
            self.stores.lookups.clear();
        }
    }

    /// Drops what holds only while no input changes.
    pub(crate) fn end_final_inputs(&mut self) {
        if let Some(rare) = &mut self.stores.rare {
            rare.remembered.clear();
        }
        self.drop_results();
    }

    pub(crate) fn clear(&mut self) {
        self.stores.sums.clear();
        self.stores.lookups.clear();
        self.stores.rare = None;
        self.noted = None;
    }

    /// Frees what a wide pass has filled, after [`Self::clear`].
    pub(crate) fn release(&mut self) {
        if self.stores.sums.sums.capacity() > SLOT_PAGE_LEN {
            self.stores.sums.sums = Vec::new();
        }
        self.stores.lookups.release();
    }
}

impl RangeStores {
    /// The shared sum of `range` when it was the last range shared.
    #[inline]
    pub(super) fn last_sum(&self, range: CellRange) -> Option<FormulaResult<f64>> {
        let known = self.sums.last.filter(|last| last.range == range);
        known.map(|last| last.sum)
    }

    /// The shared sum of `range`, whose group is `group`. It becomes the last one.
    pub(super) fn sum(&mut self, range: CellRange, group: usize) -> Option<FormulaResult<f64>> {
        let sum = self.sums.get(group)?;
        self.sums.last = Some(RangeSum { range, sum });
        Some(sum)
    }

    /// Shares the sum of a literal-only range; `groups` is the index's group count.
    pub(super) fn share_sum(
        &mut self,
        range: CellRange,
        (group, groups): (usize, usize),
        sum: FormulaResult<f64>,
    ) {
        self.sums.insert(group, groups, sum);
        self.sums.last = Some(RangeSum { range, sum });
    }

    fn rare(&mut self) -> &mut RareStores {
        self.rare.get_or_insert_default()
    }

    /// Counts a search of `list`, and gives its search state once it is searched
    /// so often that an index pays off. An index over `settled` values counts
    /// towards their limit; without room there is none.
    pub(super) fn list_index(
        &mut self,
        list: KnownList,
        part: ListPart,
        settled: Option<usize>,
    ) -> Option<&SearchState> {
        let rare = self.rare.get_or_insert_default();
        let state = match list.group {
            Some((group, groups)) => self.lookups.get(group, groups, part),
            None => rare.remembered.get(list.range, part)?,
        };
        if !state.counts_to_index() {
            return None;
        }
        let needed = settled.map_or(0, |entries| entries * INDEX_ENTRY_BYTES);
        if *state.index_bytes() < needed {
            if !rare.settled.charge(needed) {
                return None;
            }
            *state.index_bytes() = needed;
        }
        Some(&state.search)
    }

    /// What the pass knows about a part of `list`. `None` when it no longer
    /// remembers a range that one formula reads.
    pub(super) fn list_state(
        &mut self,
        list: KnownList,
        part: ListPart,
    ) -> Option<&mut LookupRangeState> {
        match list.group {
            Some((group, groups)) => Some(self.lookups.get(group, groups, part)),
            None => self.rare.as_deref_mut()?.remembered.get(list.range, part),
        }
    }

    /// Remembers a range that one formula reads. Gives whether the pass has just
    /// read a range with the same start.
    pub(super) fn remember_list(&mut self, range: CellRange) -> bool {
        let rare = self.rare();
        let (is_repeated, freed) = rare.remembered.remember(range);
        rare.settled.give_back(freed);
        is_repeated
    }

    pub(super) fn settled(&mut self) -> &mut SettledStore {
        &mut self.rare().settled
    }

    /// The sorted numbers of range group `group`.
    pub(super) fn ordered(&self, group: usize) -> Option<OrderedRange> {
        self.rare.as_deref()?.ordered.get(group)
    }

    /// Keeps the sorted numbers of a range group; `groups` is the index's group count.
    pub(super) fn share_ordered(&mut self, (group, groups): (usize, usize), sorted: OrderedRange) {
        self.rare().ordered.insert(group, groups, sorted);
    }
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
    fn get(&self, group: usize) -> Option<FormulaResult<f64>> {
        let slot = usize_from_u32(*self.slots.get(group)?);
        self.sums
            .get(slot)
            .filter(|stored| usize_from_u32(stored.group) == group)
            .map(|stored| stored.sum)
    }

    fn insert(&mut self, group: usize, groups: usize, sum: FormulaResult<f64>) {
        if self.slots.len() != groups {
            self.slots.resize(groups, 0);
            self.slots.shrink_to_fit();
        }
        let Some(slot) = self.slots.get_mut(group) else {
            return;
        };
        *slot = u32_from_usize(self.sums.len());
        self.sums.push(GroupSum {
            group: u32_from_usize(group),
            sum,
        });
    }

    fn clear(&mut self) {
        self.sums.clear();
        self.last = None;
    }
}
