use crate::address::A1Reference;
use crate::edits::plan::PlannedList;
use crate::edits::workbook::FinishedEdit;
use crate::ids::SheetId;
use crate::object::change::ObjectChanges;
use crate::problem::Problem;
use crate::record::{choice, record, ObjectWriter};
use crate::version::Version;

choice! {
    EditStatus {
        Changed = "changed",
        Unchanged = "unchanged",
        /// Nothing in the list of edits was done.
        Refused = "refused",
    }
}

record! {
    /// Cells and the place that they have now.
    NewPlace {
        source: A1Reference = "source",
        target: A1Reference = "target",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditResult {
    pub status: EditStatus,
    /// Of the workbook after the call.
    pub version: Version,
    /// Cleared cells too.
    pub written_cells: Vec<A1Reference>,
    /// Rows that go from the end of a sheet move none.
    pub moved_cells: Vec<NewPlace>,
    /// As they are now, also those that changed along without being asked for. Empty for a
    /// check.
    pub changed_objects: ObjectChanges,
    /// The sheets whose settings changed, or moved with rows or columns. Without sheets that are
    /// gone, and empty for a check.
    pub changed_settings: Vec<SheetId>,
    /// In the order of the edits.
    pub problems: Vec<Problem>,
}

impl EditResult {
    pub(super) fn finished(list: PlannedList, edit: FinishedEdit) -> Self {
        Self {
            changed_objects: edit.changed_objects,
            changed_settings: edit.changed_settings,
            ..Self::new(list, edit.version)
        }
    }

    /// For a call that found nothing to do.
    #[must_use]
    pub fn unchanged(version: Version) -> Self {
        Self::new(PlannedList::default(), version)
    }

    /// For a call that can't be read.
    #[must_use]
    pub fn refused(problems: Vec<Problem>, version: Version) -> Self {
        Self {
            status: EditStatus::Refused,
            version,
            written_cells: Vec::new(),
            moved_cells: Vec::new(),
            changed_objects: ObjectChanges::default(),
            changed_settings: Vec::new(),
            problems,
        }
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        let mut object = ObjectWriter::open(&mut out);
        object.field("status", &self.status);
        object.field("version", &self.version);
        object.list("writtenCells", &self.written_cells);
        object.list("movedCells", &self.moved_cells);
        object.list("changedSettings", &self.changed_settings);
        object.list("problems", &self.problems);
        object.close();
        out
    }

    pub(super) fn new(list: PlannedList, version: Version) -> Self {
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
            version,
            written_cells,
            moved_cells,
            changed_objects: ObjectChanges::default(),
            changed_settings: Vec::new(),
            problems: list.problems,
        }
    }
}
