//! For tests about what a change does, not about who may make it.

use sheetwrite_document::edit::AllowedChange;
use sheetwrite_document::edit::Change;
use sheetwrite_document::edit::ChangeRefusal;
use sheetwrite_document::edit::EditPart;
use sheetwrite_document::edit::MadeBy;
use sheetwrite_document::edit::Undo;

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

    pub(crate) fn make_own(&mut self, changes: &[Change]) -> Result<MadeChanges, ChangeRefusal> {
        let mut steps = self.changes_in_steps(WholeEdit::MadeBefore);
        steps.make_own(changes)?;
        steps.finish()
    }

    pub(crate) fn make_undo(&mut self, undo: &Undo) -> Result<MadeChanges, ChangeRefusal> {
        let mut steps = self.changes_in_steps(WholeEdit::MadeBefore);
        let parts = undo.parts().iter().map(|own| own.part.clone());
        steps.make_all(parts.map(|part| (part, MadeBy::Undo)).collect())?;
        steps.finish()
    }
}

/// As somebody else hears of them, in their order.
pub(crate) fn changes_of(undo: &Undo) -> Vec<Change> {
    let parts = undo.parts().iter();
    parts
        .flat_map(|own| own.part.clone().into_changes())
        .collect()
}

impl ChangesInSteps<'_> {
    /// As this person, so that the cells wait to be saved.
    pub(crate) fn make_own(&mut self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let parts = EditPart::of_edit(changes.iter().cloned()).into_iter();
        self.make_all(parts.map(|part| (part, MadeBy::ThisPerson)).collect())
    }

    pub(crate) fn make_confirmed(&mut self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let all = changes.iter().cloned();
        self.make(all.map(AllowedChange::confirmed).collect())
    }
}
