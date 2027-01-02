//! The state of a pass that has spills.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use rustc_hash::{FxHashMap, FxHashSet};

use super::spill_holders::HeldBefore;
use super::spill_order::{cells_in, PassSpills};
use super::waits::Waits;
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
    /// belongs to, and spills whose room it took or left, each with the spill that did.
    pub(super) changed: Vec<(AbsCellKey, FormulaId)>,
    pub(super) again: Vec<(FormulaId, FormulaId)>,
    /// The areas that spills wrote or emptied since [`KeptRanges::of`] last asked.
    pub(in crate::eval) written: Vec<CellRange>,

    pub(in crate::eval) chosen: ChosenReads,
    choosers: Choosers,
    /// Where the random numbers of a formula start. It draws the same ones
    /// each time it runs in a pass, or a size drawn anew would never settle.
    seeds: FormulaMap<u64>,

    pub(in crate::eval) waits: Waits,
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
    /// Forgets what the runs so far found out. Kept are who held which cells before the
    /// pass, the random numbers, what loops showed before it, what was written, and the
    /// spills that may get cells now.
    pub(super) fn start_again(&mut self) {
        let before = std::mem::take(self);
        self.held_before = before.held_before;
        self.seeded_sheets = before.seeded_sheets;
        self.written = before.written;
        self.again = before.again;
        self.seeds = before.seeds;
        self.waits = before.waits.start_again_all();
    }

    pub(super) fn note_run(&mut self, id: FormulaId) {
        self.ran.insert(id);
    }

    pub(super) fn has_run(&self, id: FormulaId) -> bool {
        self.ran.contains(id)
    }

    /// [`Self::choosers_of`] for the cells of `area`. Lists them only if a formula of the
    /// pass chose what it reads.
    pub(super) fn choosers_of_area(&mut self, area: Option<CellRange>) -> Vec<FormulaId> {
        if self.chosen.iter().next().is_none() {
            return Vec::new();
        }
        self.choosers_of(&cells_in(area.as_slice()))
    }

    /// The formulas that OFFSET or INDIRECT led into `area`, which may be a whole column.
    pub(super) fn choosers_into(&self, area: CellRange) -> impl Iterator<Item = FormulaId> + '_ {
        let chosen = self.chosen.iter();
        chosen
            .filter(move |(_, reads)| reads.ranges.iter().any(|range| range.meets(area)))
            .map(|&(id, _)| id)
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
