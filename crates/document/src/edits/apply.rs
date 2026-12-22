use crate::edits::edit::Edit;
use crate::edits::plan::plan_edits;
use crate::edits::problems::no_room_problem;
use crate::edits::result::{EditResult, EditStatus};
use crate::edits::workbook::{EditableWorkbook, EditedWorkbook};
use crate::protected_range::ProtectedRange;
use crate::record::{checked_list, choice, record};
use crate::short_text::ShortText;

choice! {
    /// What to do about a cell that a permission refuses. Any other failure
    /// refuses the whole list.
    OnRefusedCell {
        RejectBatch = "rejectBatch",
        /// Leaves the cell as it is and names it in the result.
        Skip = "skip",
    }
}

checked_list! {
    Permissions of ShortText, up to 1_000
}

record! {
    EditOptions {
        on_refused_cell: OnRefusedCell = "onRefusedCell",
        /// The workbook's, and those for this call.
        permissions: Permissions = "permissions",
    }
}

impl Default for EditOptions {
    fn default() -> Self {
        Self {
            on_refused_cell: OnRefusedCell::RejectBatch,
            permissions: Permissions(Vec::new()),
        }
    }
}

impl EditOptions {
    /// A range without a permission is closed to everyone.
    pub(super) fn allows(&self, range: &ProtectedRange) -> bool {
        range
            .permission
            .as_ref()
            .is_some_and(|needed| self.permissions.0.contains(needed))
    }
}

/// Says what [`apply_edits`] would do, and changes nothing.
#[must_use]
pub fn check_edits(
    edits: Vec<Edit>,
    workbook: &dyn EditedWorkbook,
    options: &EditOptions,
) -> EditResult {
    let plan = plan_edits(edits, workbook, options);

    EditResult::new(
        plan.status,
        workbook.local_revision(),
        plan.written_cells,
        plan.problems,
    )
}

/// Makes all the edits, or none of them when one is refused.
pub fn apply_edits(
    edits: Vec<Edit>,
    workbook: &mut dyn EditableWorkbook,
    options: &EditOptions,
) -> EditResult {
    let mut plan = plan_edits(edits, workbook, options);

    if plan.status == EditStatus::Changed {
        if let Err(no_room) = workbook.apply(plan.steps) {
            plan.status = EditStatus::Refused;
            plan.written_cells.clear();
            plan.problems.push(no_room_problem(no_room));
        }
    }

    EditResult {
        was_applied: Some(plan.status == EditStatus::Changed),
        ..EditResult::new(
            plan.status,
            workbook.local_revision(),
            plan.written_cells,
            plan.problems,
        )
    }
}
