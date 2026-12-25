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
/// To learn which of some cells can't be changed, check an [`Edit::ClearCells`] for them
/// with [`OnRefusedCell::Skip`]: its problems with the codes `protected`, `locked`,
/// `protected-sheet` and `not-loaded` name them.
pub fn check_edits(
    edits: Vec<Edit>,
    mut workbook: impl EditableWorkbook,
    options: &EditOptions,
) -> EditResult {
    let local_revision = workbook.local_revision();
    let mut list = plan_edits(edits, &mut workbook, options);
    let left = list.take_changes();
    if !list.is_refused {
        // Only making it tells whether a move tears a merge or a table apart.
        let has_moves = left.iter().any(|allowed| allowed.change().is_structural());
        let checked = if has_moves {
            let made = workbook.make(left);
            made.and_then(|()| workbook.check_changes(Vec::new()))
        } else {
            workbook.check_changes(left)
        };
        if let Err(refusal) = checked {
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
    let refreshes_links = edits.iter().any(is_refresh);
    let mut list = plan_edits(edits, &mut workbook, options);
    let left = list.take_changes();
    if !list.is_refused {
        if let Err(refusal) = workbook.make(left) {
            list.refuse(change_problem(refusal));
        }
    }

    let mut finished = None;
    let has_changes = list.has_changes();
    if has_changes {
        // A user who lacks a permission couldn't undo what it was given for. And after a
        // refresh, Ctrl+Z means what the user did before it.
        let undo_list = if options.permissions.as_slice().is_empty() && !refreshes_links {
            UndoList::Added
        } else {
            UndoList::LeftOut
        };
        match workbook.finish(undo_list) {
            Ok(edit) => finished = Some(edit),
            Err(refusal) => list.refuse(change_problem(refusal)),
        }
    } else {
        workbook.take_back();
    }

    let revision_after = finished.as_ref().map(|edit| edit.local_revision);
    let mut result = EditResult {
        was_applied: Some(finished.is_some()),
        is_saved: finished.is_some().then_some(false),
        ..EditResult::new(list, revision_after.unwrap_or(revision_before))
    };
    if let Some(edit) = finished {
        result.effects.changed_objects = edit.changed_objects;
    }
    result
}

/// Plans each edit when the ones before it are made: a lock or a rule can read what
/// they wrote, or what was calculated from it. The changes of the last edit are left
/// in the list.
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

    if edits.iter().any(is_refresh) && !edits.iter().all(is_refresh) {
        let message = "New values of linked workbooks can't be undone, and the other edits can.";
        let problem = Problem::new(ProblemCode::InvalidEdit, message);
        list.refuse(problem.with_hint("Send setLinkedValues in a list of its own."));
        return list;
    }

    for (index, edit) in (0..).zip(edits) {
        let earlier = list.take_changes();
        if !earlier.is_empty() {
            if let Err(refusal) = workbook.make(earlier) {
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

const fn is_refresh(edit: &Edit) -> bool {
    matches!(edit, Edit::SetLinkedValues { .. })
}

fn changed_since(expected: Option<u32>, workbook: &impl EditedWorkbook) -> Option<Problem> {
    let current = workbook.local_revision();
    let earlier = expected.filter(|revision| *revision != current)?;

    let message = format!("The workbook is at revision {current}, not {earlier}.");
    Some(Problem::new(ProblemCode::WorkbookChanged, message))
}
