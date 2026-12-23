//! The state of a pass while its spills run in waves.

use rustc_hash::FxHashSet;

use super::spill_holders::HeldBefore;
use super::spill_loops::{Phase, Swing};
use super::waves::WaveSpills;
use crate::eval::dependency::ChosenReads;
use crate::eval::random::RandomSource;
use crate::eval::reference::{finish_runtime_reads, start_runtime_reads, RuntimeReads};
use crate::formula_slots::{FormulaBits, FormulaId, FormulaMap, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::spill::VacatedSpill;
use crate::types::{AbsCellKey, FormulaEntry};

#[derive(Default)]
pub(crate) struct Waves {
    pub(in crate::eval) spills: WaveSpills,
    /// The cells that spills built in this wave.
    pub(super) spill_work: usize,
    /// The spill an anchor held before its new one, reused by every anchor.
    pub(super) vacated_spill: VacatedSpill,
    pub(super) held_before: HeldBefore,
    pub(super) seeded_sheets: FxHashSet<SheetHandle>,

    /// Counts the results written.
    clock: u32,
    /// The formulas with a result, and `clock` when each got its last one, by
    /// the index of its id.
    pub(super) ran: FormulaWork,
    last_runs: Vec<u32>,
    /// The cells that changed and the spills that have to run again, each with
    /// the last formula, by its `clock`, that doesn't know it yet.
    pub(super) changed: Vec<(AbsCellKey, u32)>,
    pub(super) again: Vec<(FormulaId, u32)>,
    /// The spills that turned out to read their own cells. As in Excel, whoever
    /// reads one by a written reference is on the loop too, whatever its formula
    /// makes of the error.
    pub(super) found_loops: Vec<(AbsCellKey, u32)>,

    pub(super) chosen: ChosenReads,
    /// Where the random numbers of a formula start. It draws the same ones
    /// each time it runs in a pass, or a size drawn anew would never settle.
    seeds: FormulaMap<u64>,

    /// Whether a formula ran twice, or a wave had a loop among the cells that
    /// its spills may fill. Without either no loop changed a cell.
    pub(super) may_loop: bool,
    /// Whether the edit wrote a formula, which can close a loop that changes no
    /// cell.
    pub(super) has_new_formulas: bool,
    /// Spills in a loop that started again from empty cells.
    pub(super) restarted: FormulaBits,
    /// Formulas whose result stays for the rest of the pass, because of a loop.
    pub(super) looping: FormulaBits,
    pub(super) swing: Swing,
}

/// A run being recorded, with what it interrupted.
pub(in crate::eval) struct RecordedRun {
    id: FormulaId,
    enclosing: Option<RuntimeReads>,
    enclosing_draws: Option<u64>,
}

impl Waves {
    pub(super) const fn clock(&self) -> u32 {
        self.clock
    }

    pub(super) fn note_run(&mut self, id: FormulaId) {
        self.clock += 1;
        self.ran.insert(id);
        if self.last_runs.len() <= id.index() {
            self.last_runs.resize(id.index() + 1, 0);
        }
        self.last_runs[id.index()] = self.clock;
    }

    /// Whether `id` ran last by `clock`, or never.
    pub(super) fn ran_by(&self, id: FormulaId, clock: u32) -> bool {
        self.last_runs.get(id.index()).is_none_or(|&at| at <= clock)
    }

    /// Has the spill `id` run after what changes now.
    pub(super) fn run_again(&mut self, id: FormulaId) {
        self.again.push((id, self.clock));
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
        if reads.ranges.is_empty() && self.chosen.get(run.id).is_none() {
            return;
        }
        if matches!(self.swing.phase(), Phase::Watched) {
            let all = self
                .swing
                .chosen
                .get_or_insert(run.id, RuntimeReads::default());
            all.ranges.extend(&reads.ranges);
            all.merged |= reads.merged;
        }
        *self
            .chosen
            .get_or_insert(run.id, RuntimeReads::default()) = reads;
    }
}
