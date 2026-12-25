use sheetwrite_base::number_conversion::u32_from_usize;

use crate::address::A1Reference;
use crate::edits::plan::PlannedList;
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
        problems: Option<u32> = "problems",
    }
}

record! {
    EditEffects {
        /// Cleared cells too.
        written_cells: WrittenCells = "writtenCells",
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
    /// For a call that found nothing to do.
    #[must_use]
    pub fn unchanged(local_revision: u32) -> Self {
        Self::new(PlannedList::default(), local_revision)
    }

    pub(super) fn new(list: PlannedList, local_revision: u32) -> Self {
        let mut problems = list.problems;
        // Nothing of a refused list is written.
        let mut written_cells = if list.is_refused {
            Vec::new()
        } else {
            list.written_cells
        };
        let status = match (list.is_refused, written_cells.is_empty()) {
            (true, _) => EditStatus::Refused,
            (false, true) => EditStatus::Unchanged,
            (false, false) => EditStatus::Changed,
        };
        if problems.len() > LISTED_MAX {
            problems.sort_by_key(|problem| problem.severity != ProblemSeverity::Error);
        }

        let omitted_counts = OmittedCounts {
            written_cells: cut(&mut written_cells),
            problems: cut(&mut problems),
        };

        Self {
            status,
            was_applied: None,
            is_saved: None,
            local_revision,
            effects: EditEffects {
                written_cells: WrittenCells(written_cells),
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
