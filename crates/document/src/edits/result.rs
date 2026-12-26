use crate::address::A1Reference;
use crate::edits::plan::PlannedList;
use crate::edits::workbook::FinishedEdit;
use crate::object::change::ObjectChanges;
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

/// Cells and the place that they have now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPlace {
    pub source: A1Reference,
    pub target: A1Reference,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditResult {
    pub status: EditStatus,
    pub local_revision: u32,
    /// Cleared cells too.
    pub written_cells: Vec<A1Reference>,
    /// Rows that go from the end of a sheet move none.
    pub moved_cells: Vec<NewPlace>,
    /// As they are now, also those that changed along without being asked for. Empty for a
    /// check.
    pub changed_objects: ObjectChanges,
    /// In the order of the edits.
    pub problems: Vec<Problem>,
}

impl EditResult {
    pub(super) fn finished(list: PlannedList, edit: FinishedEdit) -> Self {
        Self {
            changed_objects: edit.changed_objects,
            ..Self::new(list, edit.local_revision)
        }
    }

    /// For a call that found nothing to do.
    #[must_use]
    pub fn unchanged(local_revision: u32) -> Self {
        Self::new(PlannedList::default(), local_revision)
    }

    pub(super) fn new(list: PlannedList, local_revision: u32) -> Self {
        let status = match (list.is_refused, list.has_changes()) {
            (true, _) => EditStatus::Refused,
            (false, true) => EditStatus::Changed,
            (false, false) => EditStatus::Unchanged,
        };
        // Nothing of a refused list is done.
        let (written_cells, moved_cells) = if list.is_refused {
            (Vec::new(), Vec::new())
        } else {
            (list.written_cells, list.moved_cells)
        };

        Self {
            status,
            local_revision,
            written_cells,
            moved_cells,
            changed_objects: ObjectChanges::default(),
            problems: list.problems,
        }
    }
}
