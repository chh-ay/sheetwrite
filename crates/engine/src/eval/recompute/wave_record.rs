//! What a pass remembers of each formula while its spills run in waves: when it
//! ran, what it chose to read, and its random numbers.

use rustc_hash::FxHashMap;

use crate::eval::dependency::ChosenReads;
use crate::eval::random::RandomSource;
use crate::eval::reference::{finish_runtime_reads, start_runtime_reads, RuntimeReads};
use crate::formula_slots::FormulaId;
use crate::types::FormulaEntry;

#[derive(Default)]
pub(crate) struct WaveRecord {
    /// The formulas whose result this wave wrote, in that order.
    pub(super) runs: Vec<FormulaId>,
    pub(super) chosen: ChosenReads,
    /// Everything formulas chose since the waves are watched for a swing.
    pub(super) watched: Option<ChosenReads>,
    /// Where the random numbers of a formula start. It draws the same ones
    /// each time it runs in a pass, or a size drawn anew would never settle.
    seeds: FxHashMap<FormulaId, u64>,
}

/// A run being recorded, with what it interrupted.
pub(in crate::eval) struct RecordedRun {
    id: FormulaId,
    enclosing: Option<RuntimeReads>,
    enclosing_draws: Option<u64>,
}

impl WaveRecord {
    pub(in crate::eval) fn start(
        &mut self,
        id: FormulaId,
        entry: &FormulaEntry,
        random: &RandomSource,
    ) -> RecordedRun {
        let enclosing_draws = entry.volatile().then(|| {
            let seed = *self.seeds.entry(id).or_insert_with(|| random.next_seed());
            random.replace_state(seed)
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
        if reads.ranges.is_empty() {
            self.chosen.remove(&run.id);
            return;
        }
        if let Some(watched) = &mut self.watched {
            let all = watched.entry(run.id).or_default();
            all.ranges.extend(&reads.ranges);
            all.merged |= reads.merged;
        }
        self.chosen.insert(run.id, reads);
    }
}
