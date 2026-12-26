//! For tests about what a change does, not about who may make it.

use sheetwrite_document::{AllowedChange, Change, ChangeRefusal, Undo};

use super::changes_in_steps::{ChangesInSteps, WholeEdit};
use super::made_changes::MadeChanges;
use crate::store::CellStore;

impl CellStore {
    pub(crate) fn make_confirmed(
        &mut self,
        changes: &[Change],
    ) -> Result<MadeChanges, ChangeRefusal> {
        let mut steps = self.changes_in_steps(WholeEdit::MadeBefore);
        steps.make_confirmed(changes)?;
        steps.finish()
    }

    pub(crate) fn make_undo(&mut self, undo: &Undo) -> Result<MadeChanges, ChangeRefusal> {
        let mut steps = self.changes_in_steps(WholeEdit::MadeBefore);
        steps.try_undo(undo.changes())?;
        steps.finish()
    }
}

impl ChangesInSteps<'_> {
    pub(crate) fn make_confirmed(&mut self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let all = changes.iter().cloned();
        self.make(all.map(AllowedChange::confirmed).collect())
    }
}
