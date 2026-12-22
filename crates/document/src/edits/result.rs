use sheetwrite_base::number_conversion::u32_from_usize;

use crate::address::A1Reference;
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
        local_revision: u32 = "localRevision",
        effects: EditEffects = "effects",
        /// In the order of the edits. When there are too many, errors are kept
        /// before the others.
        problems: Problems = "problems",
    }
}

impl EditResult {
    pub(super) fn new(
        status: EditStatus,
        local_revision: u32,
        mut written_cells: Vec<A1Reference>,
        mut problems: Vec<Problem>,
    ) -> Self {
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
