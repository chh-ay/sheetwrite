use sheetwrite_base::number_conversion::u32_from_usize;

use crate::address::A1Reference;
use crate::edits::plan::PlannedList;
use crate::object::change::ObjectChanges;
use crate::problem::{Problem, ProblemSeverity};
use crate::record::{checked_list, choice, record};

/// Longer lists end here, and the result counts what it leaves out.
const LISTED_MAX: usize = 1_000;

choice! {
    EditStatus {
        Changed = "changed",
        Unchanged = "unchanged",
        /// Nothing in the list of edits was done.
        Refused = "refused",
    }
}

checked_list! {
    WrittenCells of A1Reference, up to LISTED_MAX
}

record! {
    /// Cells and the place that they have now.
    NewPlace {
        source: A1Reference = "source",
        target: A1Reference = "target",
    }
}

checked_list! {
    NewPlaces of NewPlace, up to LISTED_MAX
}

checked_list! {
    Problems of Problem, up to LISTED_MAX
}

impl Problems {
    pub(super) fn first_of(mut problems: Vec<Problem>) -> Self {
        problems.truncate(LISTED_MAX);
        Self(problems)
    }
}

record! {
    OmittedCounts {
        written_cells: Option<u32> = "writtenCells",
        moved_cells: Option<u32> = "movedCells",
        problems: Option<u32> = "problems",
    }
}

record! {
    EditEffects {
        /// Cleared cells too.
        written_cells: WrittenCells = "writtenCells",
        /// As they are now, also those that changed along without being asked for. Empty
        /// for a check.
        changed_objects: ObjectChanges = "changedObjects",
        /// Rows that go from the end of a sheet move none.
        moved_cells: NewPlaces = "movedCells",
        omitted_counts: OmittedCounts = "omittedCounts",
    }
}

record! {
    EditResult {
        status: EditStatus = "status",
        /// Only after applying: whether anything changed.
        was_applied: Option<bool> = "wasApplied",
        /// Only after a change was applied. It is made in the workbook, and a data
        /// source or a file doesn't have it yet.
        is_saved: Option<bool> = "saved",
        local_revision: u32 = "localRevision",
        effects: EditEffects = "effects",
        /// In the order of the edits. When there are too many, errors are kept
        /// before the others.
        problems: Problems = "problems",
    }
}

impl EditResult {
    pub(super) fn new(list: PlannedList, local_revision: u32) -> Self {
        let status = match (list.is_refused, list.has_changes()) {
            (true, _) => EditStatus::Refused,
            (false, true) => EditStatus::Changed,
            (false, false) => EditStatus::Unchanged,
        };
        let mut problems = list.problems;
        // Nothing of a refused list is done.
        let (mut written_cells, mut moved_cells) = if list.is_refused {
            (Vec::new(), Vec::new())
        } else {
            (list.written_cells, list.moved_cells)
        };
        if problems.len() > LISTED_MAX {
            problems.sort_by_key(|problem| problem.severity != ProblemSeverity::Error);
        }

        let omitted_counts = OmittedCounts {
            written_cells: cut(&mut written_cells),
            moved_cells: cut(&mut moved_cells),
            problems: cut(&mut problems),
        };

        Self {
            status,
            was_applied: None,
            is_saved: None,
            local_revision,
            effects: EditEffects {
                written_cells: WrittenCells(written_cells),
                changed_objects: ObjectChanges::default(),
                moved_cells: NewPlaces(moved_cells),
                omitted_counts,
            },
            problems: Problems(problems),
        }
    }
}

/// Shortens the list and says by how much.
fn cut<T>(list: &mut Vec<T>) -> Option<u32> {
    let omitted_count = list.len().saturating_sub(LISTED_MAX);
    list.truncate(LISTED_MAX);

    (omitted_count > 0).then(|| u32_from_usize(omitted_count))
}
