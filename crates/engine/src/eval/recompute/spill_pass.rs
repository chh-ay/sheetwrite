//! The state of a pass that has spills.

use rustc_hash::{FxHashMap, FxHashSet};

use super::spill_holders::HeldBefore;
use super::spill_order::PassSpills;
use crate::eval::dependency::ChosenReads;
use crate::eval::random::RandomSource;
use crate::eval::rectangles::Rectangles;
use crate::eval::reference::{finish_runtime_reads, start_runtime_reads, RuntimeReads};
use crate::formula_slots::{FormulaBits, FormulaId, FormulaMap};
use crate::sheet_handle::SheetHandle;
use crate::spill::VacatedSpill;
use crate::types::{AbsCellKey, CellRange, FormulaEntry, Value};

#[derive(Default)]
pub(crate) struct SpillPass {
    pub(in crate::eval) spills: PassSpills,
    /// Where the spills probably are, built when a formula first reads a cell
    /// that one may fill.
    pub(super) expected: Option<Rectangles<FormulaId>>,
    /// The spills that have to run again.
    pub(super) queue: Vec<FormulaId>,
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

    pub(super) chosen: ChosenReads,
    choosers: Choosers,
    /// Where the random numbers of a formula start. It draws the same ones
    /// each time it runs in a pass, or a size drawn anew would never settle.
    seeds: FormulaMap<u64>,

    /// Spills in a loop that started again from empty cells.
    pub(super) restarted: FormulaBits,
    /// All cells that a spill in a loop wanted.
    pub(super) wanted: FormulaMap<Option<CellRange>>,
    /// Formulas whose result stays, because of a loop, until a spill outside that
    /// loop changes what it read.
    pub(in crate::eval) looping: FormulaBits,
    /// What the formulas of loops that iterate showed before the pass.
    pub(super) starts: FormulaMap<Option<Value>>,
    pub(super) joined: JoinedLoops,
}

/// What a pass that iterates knows about its loops. Nothing of it is forgotten,
/// also when the cells of their spills change, so the pass ends: loops only grow
/// together, and those that open others without a way back form no circle.
#[derive(Default)]
pub(super) struct JoinedLoops {
    /// The loop of each formula that was in one.
    loop_of: FormulaMap<usize>,
    members: Vec<Vec<FormulaId>>,
    /// Which of the settled loops, counted up, each formula was in last.
    settled_in: FormulaMap<usize>,
    settled_count: usize,
    /// Settled loops that ran again: the formula in the loop, and the spill outside
    /// it that changed what the formula read.
    opened: Vec<(FormulaId, FormulaId)>,
}

impl JoinedLoops {
    /// Joins `formulas` and all loops that one of them was in. Returns the whole
    /// loop.
    pub(super) fn join(&mut self, formulas: &[FormulaId]) -> &[FormulaId] {
        let at = self.members.len();
        let mut all = Vec::with_capacity(formulas.len());
        for &id in formulas {
            match self.loop_of.get(id).copied() {
                Some(before) => all.append(&mut self.members[before]),
                None => all.push(id),
            }
        }
        for &id in &all {
            *self.loop_of.get_or_insert(id, at) = at;
        }
        self.members.push(all);
        &self.members[at]
    }

    /// Records that `formulas` were settled together. One that still ran wasn't,
    /// although it is in their loop.
    pub(super) fn note_settled(&mut self, formulas: &[FormulaId]) {
        self.settled_count += 1;
        for &id in formulas {
            *self.settled_in.get_or_insert(id, 0) = self.settled_count;
        }
    }

    /// Whether both formulas were last settled together.
    pub(super) fn are_settled_together(&self, id: FormulaId, other: FormulaId) -> bool {
        let own = self.settled_in.get(id);
        own.is_some() && own == self.settled_in.get(other)
    }

    pub(super) fn note_opened(&mut self, id: FormulaId, outside: FormulaId) {
        if !self.opened.contains(&(id, outside)) {
            self.opened.push((id, outside));
        }
    }

    /// The other formulas in the loop of `id`, and those in loops that the spill
    /// `id` opened.
    pub(super) fn resting_on(&self, id: FormulaId) -> impl Iterator<Item = FormulaId> + '_ {
        let own = self.loop_of.get(id).map(|&at| self.members[at].iter());
        let opened = self
            .opened
            .iter()
            .filter(move |&&(_, outside)| outside == id);
        own.into_iter()
            .flatten()
            .copied()
            .chain(opened.map(|&(reader, _)| reader))
    }
}

/// A spill that changed cells after a formula may have read them. The formula
/// ran again, and that run showed whether it reads them.
pub(super) struct LateSpill {
    pub(super) spill: FormulaId,
    /// `None` while it only changed the room that the formula has.
    pub(super) area: Option<CellRange>,
    /// Whether the spill took or left cells that the formula wants for its own.
    pub(super) gave_room: bool,
    /// Whether the formula did read one of them, or the spill changed the room it
    /// has more than once. From then on it runs only after the spill.
    pub(super) is_read: bool,
    /// Whether the spill changed once more after the formula had waited for it.
    /// Then it may rest on the formula itself.
    pub(super) changed_again: bool,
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
    /// Those led to larger ranges, the first `in_tree` of them also in `tree`.
    of_ranges: Vec<(CellRange, FormulaId)>,
    tree: Option<Rectangles<FormulaId>>,
    in_tree: usize,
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

    pub(super) fn want(&mut self, id: FormulaId, area: CellRange) {
        let all = self.wanted.get_or_insert(id, None);
        *all = Some(all.map_or(area, |known| crate::eval::range_union(known, area)));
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
                is_read: false,
                changed_again: false,
            });
        }
        &mut late[at]
    }

    /// Records that `spill` took or left cells that the spill `id` wants. The size
    /// of `spill` may stay as it is now, whatever `id` shows, so only the second
    /// time has `id` wait for it.
    pub(super) fn note_room(&mut self, id: FormulaId, spill: FormulaId) {
        let known = self.late_spill(id, spill);
        known.is_read |= known.gave_room;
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
        known.changed_again |= known.is_read;
        known.area != before || known.is_read
    }

    /// Whether `spill` changed again after the formula `id` had waited for it.
    pub(super) fn changed_again(&self, id: FormulaId, spill: FormulaId) -> bool {
        let mut late = self.late.get(id).into_iter().flatten();
        late.any(|known| known.spill == spill && known.changed_again)
    }

    /// The formulas that wait for the spill `id`, because they read its cells or
    /// want the room it has.
    pub(super) fn waiting_for(&self, id: FormulaId) -> impl Iterator<Item = FormulaId> + '_ {
        let waits = move |late: &LateSpill| late.spill == id && late.is_read;
        let waiting = self
            .late
            .iter()
            .filter(move |(_, late)| late.iter().any(waits));
        waiting.map(|&(reader, _)| reader)
    }

    /// Records which spills the last run of `id` read.
    pub(in crate::eval) fn note_read_spills(&mut self, id: FormulaId, spills: &[FormulaId]) {
        for known in self.late.get_or_insert(id, Vec::new()) {
            known.is_read |= spills.contains(&known.spill);
        }
    }

    /// The formulas that OFFSET or INDIRECT led to one of `cells`.
    pub(super) fn choosers_of(&mut self, cells: &[AbsCellKey]) -> Vec<FormulaId> {
        const FEW: usize = 64;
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
                known.of_ranges.push((range, id));
            }
        }
        if known.of_ranges.len() - known.in_tree > FEW.max(known.in_tree) {
            known.tree = Some(Rectangles::new(known.of_ranges.clone()));
            known.in_tree = known.of_ranges.len();
        }

        let reads = |id: FormulaId, cell: AbsCellKey| {
            let chosen = self.chosen.get(id);
            chosen.is_some_and(|reads| reads.ranges.iter().any(|range| range.contains(cell)))
        };
        let known = &self.choosers;
        for &cell in cells {
            let led_here = known.of_cells.get(&cell).into_iter().flatten().copied();
            found.extend(led_here.filter(|&id| reads(id, cell)));
            if let Some(tree) = &known.tree {
                let meeting = tree.all_meeting(CellRange::of_cell(cell));
                found.extend(meeting.filter(|&id| reads(id, cell)));
            }
            let newer = known.of_ranges[known.in_tree..].iter();
            let meeting = newer
                .filter(|(range, _)| range.contains(cell))
                .map(|&(_, id)| id);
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
