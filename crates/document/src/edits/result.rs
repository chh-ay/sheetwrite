use crate::address::A1Reference;
use crate::edits::plan::PlannedList;
use crate::problem::Problem;
use crate::record::choice;

choice! {
    EditStatus {
        Changed = "changed",
        Unchanged = "unchanged",
        /// Nothing in the list of edits was done.
        Refused = "refused",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditResult {
    pub status: EditStatus,
    pub local_revision: u32,
    /// Cleared cells too.
    pub written_cells: Vec<A1Reference>,
    /// In the order of the edits.
    pub problems: Vec<Problem>,
}

impl EditResult {
    /// For a call that found nothing to do.
    #[must_use]
    pub fn unchanged(local_revision: u32) -> Self {
        Self::new(PlannedList::default(), local_revision)
    }

    pub(super) fn new(list: PlannedList, local_revision: u32) -> Self {
        // Nothing of a refused list is written.
        let written_cells = if list.is_refused {
            Vec::new()
        } else {
            list.written_cells
        };
        let status = match (list.is_refused, written_cells.is_empty()) {
            (true, _) => EditStatus::Refused,
            (false, true) => EditStatus::Unchanged,
            (false, false) => EditStatus::Changed,
        };

        Self {
            status,
            local_revision,
            written_cells,
            problems: list.problems,
        }
    }
}
