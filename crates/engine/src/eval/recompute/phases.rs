use rustc_hash::FxHashMap;

use crate::formula_slots::{FormulaId, FormulaWork};
use crate::types::FormulaError;

/// What is left to do for a formula in a pass that orders spills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Runs once what it reads is settled.
    Due,
    /// Runs only if a spill changes a cell that it reads.
    MayChange,
    /// Due, with this error in place of its result.
    Refused(FormulaError),
    Settled,
    /// Keeps its result even if what it reads changes: it ended a loop, or was
    /// refused.
    Finished,
}

impl Phase {
    pub(super) const fn runs(self) -> bool {
        matches!(self, Self::Due | Self::Refused(_))
    }

    pub(super) const fn is_unsettled(self) -> bool {
        matches!(self, Self::Due | Self::MayChange | Self::Refused(_))
    }
}

/// The phases of all spills of the pass, and of the ordinary formulas for
/// which "selected and without a result yet" does not say enough.
#[derive(Default)]
pub(super) struct FormulaPhases {
    phases: FxHashMap<FormulaId, (Phase, usize)>,
    unsettled: usize,
}

impl FormulaPhases {
    pub(super) fn get(&self, id: FormulaId) -> Option<Phase> {
        self.phases.get(&id).map(|&(phase, _)| phase)
    }

    pub(super) fn set(&mut self, id: FormulaId, phase: Phase) {
        let (stored, _) = self.phases.entry(id).or_insert((Phase::Settled, 0));
        let before = std::mem::replace(stored, phase);
        self.count_change(before, phase);
    }

    /// Counts a run of `id` and returns how many there were.
    pub(super) fn count_run(&mut self, id: FormulaId) -> usize {
        self.phases.get_mut(&id).map_or(0, |(_, runs)| {
            *runs += 1;
            *runs
        })
    }

    pub(super) fn forget(&mut self, id: FormulaId) {
        if let Some((before, _)) = self.phases.remove(&id) {
            self.count_change(before, Phase::Settled);
        }
    }

    fn count_change(&mut self, before: Phase, after: Phase) {
        self.unsettled += usize::from(after.is_unsettled());
        self.unsettled -= usize::from(before.is_unsettled());
    }

    pub(super) fn is_finished(&self, id: FormulaId) -> bool {
        self.get(id) == Some(Phase::Finished)
    }

    pub(super) fn len(&self) -> usize {
        self.phases.len()
    }

    pub(super) const fn unsettled_count(&self) -> usize {
        self.unsettled
    }

    pub(super) fn unsettled_ids(&self) -> FormulaWork {
        let mut ids = FormulaWork::default();
        for (&id, &(phase, _)) in &self.phases {
            if phase.is_unsettled() {
                ids.insert(id);
            }
        }
        ids
    }
}
