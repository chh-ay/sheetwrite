use crate::edits::edit::Edit;
use crate::edits::plan::plan_edits;
use crate::edits::problems::no_room_problem;
use crate::edits::result::{EditResult, EditStatus};
use crate::edits::workbook::{EditableWorkbook, EditedWorkbook, UndoList};
use crate::record::{checked_list, choice, record};
use crate::short_text::KeptText;

choice! {
    /// What to do about a cell that a permission or a validation rule refuses.
    /// Any other failure refuses the whole list.
    OnRefusedCell {
        RejectBatch = "rejectBatch",
        /// Leaves the cell as it is and names it in the result.
        Skip = "skip",
    }
}

checked_list! {
    #[derive(Default)]
    Permissions of KeptText, up to 1_000
}

record! {
    EditOptions {
        on_refused_cell: OnRefusedCell = "onRefusedCell",
        /// For this call, besides those of the workbook. An app uses them for what
        /// its user may not do. Such edits aren't in the list of what the user can
        /// undo.
        permissions: Permissions = "permissions",
        /// Writes values without asking the validation rules, as Excel does when
        /// it pastes and fills. Protected cells stay closed.
        ignores_validation: bool = "ignoreValidation",
        /// Refuses the list when the workbook has changed since this revision.
        /// Without it, the list is planned on the workbook as it is now.
        expected_local_revision: Option<u32> = "expectedLocalRevision",
    }
}

impl Default for EditOptions {
    fn default() -> Self {
        Self {
            on_refused_cell: OnRefusedCell::RejectBatch,
            permissions: Permissions::default(),
            ignores_validation: false,
            expected_local_revision: None,
        }
    }
}

impl Permissions {
    pub(super) fn contains(&self, needed: &KeptText) -> bool {
        self.0.contains(needed)
    }
}

/// Says what [`apply_edits`] would do, and changes nothing.
///
/// It also tells a grid which of the selected cells to grey out: check a
/// `clearCells` for the selection with `onRefusedCell: "skip"`. Its problems with
/// the code `protected` or `not-loaded` name the cells that can't be changed.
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
        let undo_list = if options.permissions.as_slice().is_empty() {
            UndoList::Added
        } else {
            UndoList::LeftOut
        };

        if let Err(no_room) = workbook.apply(plan.steps, undo_list) {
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
