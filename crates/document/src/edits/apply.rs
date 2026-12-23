use crate::edits::edit::Edit;
use crate::edits::plan::{PlannedList, Planner};
use crate::edits::problems::change_problem;
use crate::edits::result::EditResult;
use crate::edits::workbook::{EditableWorkbook, EditedWorkbook, UndoList};
use crate::problem::{Problem, ProblemCode};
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
pub fn check_edits(
    edits: Vec<Edit>,
    mut workbook: impl EditableWorkbook,
    options: &EditOptions,
) -> EditResult {
    let local_revision = workbook.local_revision();
    let mut list = plan_edits(edits, &mut workbook, options);
    let left = list.take_changes();
    if !list.is_refused {
        if let Err(refusal) = workbook.check_changes(&left) {
            list.refuse(change_problem(refusal));
        }
    }

    workbook.take_back();
    EditResult::new(list, local_revision)
}

/// Makes all the edits, or none of them when one is refused.
pub fn apply_edits(
    edits: Vec<Edit>,
    mut workbook: impl EditableWorkbook,
    options: &EditOptions,
) -> EditResult {
    let revision_before = workbook.local_revision();
    let mut list = plan_edits(edits, &mut workbook, options);
    let left = list.take_changes();
    if !list.is_refused {
        if let Err(refusal) = workbook.make(left) {
            list.refuse(change_problem(refusal));
        }
    }

    let mut local_revision = revision_before;
    let has_changes = !list.is_refused && !list.written_cells.is_empty();
    if has_changes {
        // A user who lacks a permission couldn't undo what it was given for.
        let undo_list = if options.permissions.as_slice().is_empty() {
            UndoList::Added
        } else {
            UndoList::LeftOut
        };
        match workbook.finish(undo_list) {
            Ok(revision) => local_revision = revision,
            Err(refusal) => list.refuse(change_problem(refusal)),
        }
    } else {
        workbook.take_back();
    }

    let was_applied = has_changes && !list.is_refused;
    EditResult {
        was_applied: Some(was_applied),
        is_saved: was_applied.then_some(false),
        ..EditResult::new(list, local_revision)
    }
}

/// Plans each edit after the ones before it. Where an answer can depend on them,
/// they are made first; the changes that are left in the list aren't made yet.
fn plan_edits(
    edits: Vec<Edit>,
    workbook: &mut impl EditableWorkbook,
    options: &EditOptions,
) -> PlannedList {
    let mut list = PlannedList::default();
    if let Some(problem) = changed_since(options.expected_local_revision, workbook) {
        list.refuse(problem);
        return list;
    }

    for (index, edit) in (0..).zip(edits) {
        let needs_changes_first = Planner {
            workbook,
            options,
            list: &mut list,
        }
        .needs_changes_first(&edit);
        if needs_changes_first {
            if let Err(refusal) = workbook.make(list.take_changes()) {
                list.refuse(change_problem(refusal));
                return list;
            }
        }

        Planner {
            workbook,
            options,
            list: &mut list,
        }
        .plan(index, edit);
    }

    list
}

fn changed_since(expected: Option<u32>, workbook: &impl EditedWorkbook) -> Option<Problem> {
    let current = workbook.local_revision();
    let earlier = expected.filter(|revision| *revision != current)?;

    let message = format!("The workbook is at revision {current}, not {earlier}.");
    Some(Problem::new(ProblemCode::WorkbookChanged, message))
}
