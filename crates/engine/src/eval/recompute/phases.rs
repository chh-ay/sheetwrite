use rustc_hash::FxHashMap;

use crate::formula_slots::FormulaId;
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
    phases: FxHashMap<FormulaId, Phase>,
    unsettled: usize,
}

impl FormulaPhases {
    pub(super) fn get(&self, id: FormulaId) -> Option<Phase> {
        self.phases.get(&id).copied()
    }

    pub(super) fn set(&mut self, id: FormulaId, phase: Phase) {
        let before = self.phases.insert(id, phase);
        self.count_change(before, Some(phase));
    }

    pub(super) fn forget(&mut self, id: FormulaId) {
        let before = self.phases.remove(&id);
        self.count_change(before, None);
    }

    fn count_change(&mut self, before: Option<Phase>, after: Option<Phase>) {
        self.unsettled += usize::from(after.is_some_and(Phase::is_unsettled));
        self.unsettled -= usize::from(before.is_some_and(Phase::is_unsettled));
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

    pub(super) fn unsettled_ids(&self) -> impl Iterator<Item = FormulaId> + '_ {
        self.phases
            .iter()
            .filter(|(_, phase)| phase.is_unsettled())
            .map(|(&id, _)| id)
    }
}
