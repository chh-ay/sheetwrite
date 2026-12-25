//! For tests about what a change does, not about who may make it.

use sheetwrite_document::{AllowedChange, Change, ChangeRefusal};

use super::changes_in_steps::ChangesInSteps;
use super::made_changes::MadeChanges;
use crate::store::CellStore;

fn confirmed(changes: &[Change]) -> Vec<AllowedChange> {
    let all = changes.iter().cloned();
    all.map(AllowedChange::confirmed).collect()
}

impl CellStore {
    pub(crate) fn make_confirmed(
        &mut self,
        changes: &[Change],
    ) -> Result<MadeChanges, ChangeRefusal> {
        self.make_changes(confirmed(changes))
    }
}

impl ChangesInSteps<'_> {
    pub(crate) fn make_confirmed(&mut self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        self.make(confirmed(changes))
    }
}
