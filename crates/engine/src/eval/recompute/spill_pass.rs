//! The state of a pass that has spills.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use rustc_hash::{FxHashMap, FxHashSet};

use super::pass_loops::PassLoops;
use super::spill_holders::HeldBefore;
use super::spill_order::PassSpills;
use crate::eval::random::RandomSource;
use crate::eval::rectangles::GrowingRectangles;
use crate::eval::reference::{
    finish_runtime_reads, start_runtime_reads, ChosenReads, RuntimeReads,
};
use crate::formula_slots::{FormulaBits, FormulaId, FormulaMap};
use crate::sheet_handle::SheetHandle;
use crate::spill::VacatedSpill;
use crate::types::{AbsCellKey, CellRange, FormulaEntry};

/// A formula with the key of its cell; the first cell is the greatest.
pub(super) type ByCell = Reverse<(u128, FormulaId)>;

#[derive(Default)]
pub(crate) struct SpillPass {
    pub(in crate::eval) spills: PassSpills,
    /// The spills that have to run again, the first by cell on top.
    pub(super) queue: BinaryHeap<ByCell>,
    /// Whether every spill has its result.
    pub(super) is_done: bool,
    /// The spill an anchor held before its new one, reused by every anchor.
    pub(super) vacated_spill: VacatedSpill,
    pub(super) held_before: HeldBefore,
    pub(super) seeded_sheets: FxHashSet<SheetHandle>,

    /// The formulas that had a result in this pass.
    pub(super) ran: FormulaBits,
    /// What the running spill changed: cells, each with the formula that it
    /// belongs to, and spills that have to run again.
    pub(super) changed: Vec<(AbsCellKey, FormulaId)>,
    pub(super) again: Vec<FormulaId>,
    /// The spills that changed cells after a formula may have read them.
    pub(super) late: FormulaMap<Vec<LateSpill>>,

    pub(in crate::eval) chosen: ChosenReads,
    choosers: Choosers,
    /// Where the random numbers of a formula start. It draws the same ones
    /// each time it runs in a pass, or a size drawn anew would never settle.
    seeds: FormulaMap<u64>,

    pub(in crate::eval) loops: PassLoops,
}

/// Whether a formula waits for a spill that changed cells late.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Wait {
    /// It hasn't read one of them yet.
    No,
    /// It did read one, or the spill changed the room it has more than once. From
    /// then on it runs only after the spill.
    ForSpill,
    /// The spill changed once more after that, so it may rest on the formula itself.
    ForSpillThatChanged,
}

/// A spill that changed cells after a formula may have read them. The formula
/// ran again, and that run showed whether it reads them.
pub(super) struct LateSpill {
    pub(super) spill: FormulaId,
    /// `None` while it only changed the room that the formula has.
    pub(super) area: Option<CellRange>,
    /// Whether the spill took or left cells that the formula wants for its own.
    pub(super) gave_room: bool,
    pub(super) wait: Wait,
}

/// Finds the formulas that OFFSET or INDIRECT led to a cell. It is filled when
/// someone first asks, and can hold ranges from earlier runs, so `chosen` has the
/// last word.
#[derive(Default)]
struct Choosers {
    /// Formulas whose ranges changed since someone last asked.
    newer: Vec<FormulaId>,
    /// Those led to a single cell.
    of_cells: FxHashMap<AbsCellKey, Vec<FormulaId>>,
    /// Those led to larger ranges.
    of_ranges: GrowingRectangles<FormulaId>,
}

/// A run being recorded, with what it interrupted.
pub(in crate::eval) struct RecordedRun {
    id: FormulaId,
    enclosing: Option<RuntimeReads>,
    enclosing_draws: Option<u64>,
}

impl SpillPass {
    pub(super) fn note_run(&mut self, id: FormulaId) {
        self.ran.insert(id);
    }

    pub(super) fn has_run(&self, id: FormulaId) -> bool {
        self.ran.contains(id)
    }

    fn late_spill(&mut self, id: FormulaId, spill: FormulaId) -> &mut LateSpill {
        let late = self.late.get_or_insert(id, Vec::new());
        let known = late.iter().position(|known| known.spill == spill);
        let at = known.unwrap_or(late.len());
        if known.is_none() {
            late.push(LateSpill {
                spill,
                area: None,
                gave_room: false,
                wait: Wait::No,
            });
        }
        &mut late[at]
    }

    /// Records that `spill` took or left cells that the spill `id` wants. The size
    /// of `spill` may stay as it is now, whatever `id` shows, so only the second
    /// time has `id` wait for it.
    pub(super) fn note_room(&mut self, id: FormulaId, spill: FormulaId) {
        let known = self.late_spill(id, spill);
        if known.gave_room && known.wait == Wait::No {
            known.wait = Wait::ForSpill;
        }
        known.gave_room = true;
    }

    /// Whether the formula `id` has to run again, now that `spill` changed cells in
    /// `area`. Not if a run after an earlier change there read none of them.
    pub(super) fn is_outdated_by(
        &mut self,
        id: FormulaId,
        spill: FormulaId,
        area: CellRange,
    ) -> bool {
        let known = self.late_spill(id, spill);
        let before = known.area;
        known.area = Some(before.map_or(area, |all| crate::eval::range_union(all, area)));
        if known.wait == Wait::No {
            return known.area != before;
        }
        known.wait = Wait::ForSpillThatChanged;
        true
    }

    /// Whether `spill` changed again after the formula `id` had waited for it.
    pub(super) fn changed_again(&self, id: FormulaId, spill: FormulaId) -> bool {
        let mut late = self.late.get(id).into_iter().flatten();
        late.any(|known| known.spill == spill && known.wait == Wait::ForSpillThatChanged)
    }

    /// The formulas that wait for the spill `id`, because they read its cells or
    /// want the room it has.
    pub(super) fn waiting_for(&self, id: FormulaId) -> impl Iterator<Item = FormulaId> + '_ {
        let waits = move |late: &LateSpill| late.spill == id && late.wait != Wait::No;
        let waiting = self
            .late
            .iter()
            .filter(move |(_, late)| late.iter().any(waits));
        waiting.map(|&(reader, _)| reader)
    }

    /// Records which spills the last run of `id` read.
    pub(in crate::eval) fn note_read_spills(&mut self, id: FormulaId, spills: &[FormulaId]) {
        for known in self.late.get_or_insert(id, Vec::new()) {
            if known.wait == Wait::No && spills.contains(&known.spill) {
                known.wait = Wait::ForSpill;
            }
        }
    }

    /// The formulas that OFFSET or INDIRECT led to one of `cells`.
    pub(super) fn choosers_of(&mut self, cells: &[AbsCellKey]) -> Vec<FormulaId> {
        let mut found = Vec::new();
        if self.chosen.iter().next().is_none() {
            return found;
        }
        let known = &mut self.choosers;
        let newer = std::mem::take(&mut known.newer);
        let led_to = newer
            .iter()
            .filter_map(|&id| Some((id, &self.chosen.get(id)?.ranges)));
        for (range, id) in led_to.flat_map(|(id, ranges)| ranges.iter().map(move |&at| (at, id))) {
            let first = AbsCellKey::from_local(range.sheet, (range.row_start, range.col_start));
            if range == CellRange::of_cell(first) {
                known.of_cells.entry(first).or_default().push(id);
            } else {
                known.of_ranges.push(range, id);
            }
        }

        let reads = |id: FormulaId, cell: AbsCellKey| {
            let chosen = self.chosen.get(id);
            chosen.is_some_and(|reads| reads.ranges.iter().any(|range| range.contains(cell)))
        };
        let known = &mut self.choosers;
        for &cell in cells {
            let led_here = known.of_cells.get(&cell).into_iter().flatten().copied();
            found.extend(led_here.filter(|&id| reads(id, cell)));
            let meeting = known.of_ranges.all_meeting(CellRange::of_cell(cell));
            found.extend(meeting.filter(|&id| reads(id, cell)));
        }
        found
    }

    pub(in crate::eval) fn start(
        &mut self,
        id: FormulaId,
        entry: &FormulaEntry,
        random: &RandomSource,
    ) -> RecordedRun {
        let enclosing_draws = entry.volatile().then(|| {
            let known = self.seeds.get(id).copied();
            let seed = known.unwrap_or_else(|| random.next_seed());
            random.replace_state(*self.seeds.get_or_insert(id, seed))
        });
        RecordedRun {
            id,
            enclosing: start_runtime_reads(),
            enclosing_draws,
        }
    }

    pub(in crate::eval) fn finish(&mut self, run: RecordedRun, random: &RandomSource) {
        if let Some(state) = run.enclosing_draws {
            random.replace_state(state);
        }

        let reads = finish_runtime_reads(run.enclosing);
        let before = self.chosen.get(run.id);
        if before.map_or(reads.ranges.is_empty(), |last| last.ranges == reads.ranges) {
            return;
        }
        self.choosers.newer.push(run.id);
        *self.chosen.get_or_insert(run.id, RuntimeReads::default()) = reads;
    }
}
