//! What the person can undo and do again.

use sheetwrite_document::{Direction, FormulaReferences, OthersChange, StepLimits, Undo, UndoStep};

/// The newest step is the last one of each list.
#[derive(Debug, Default)]
pub(super) struct Steps {
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
    limits: StepLimits,
}

/// Where the step of an edit is that another edit completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StepPlace {
    Newest,
    Undone,
    /// The user has gone on since, or can't undo the edit.
    Elsewhere,
}

impl Steps {
    /// After a new edit, nothing can be done again.
    pub(super) fn add(&mut self, undo: Undo, revision: u32) {
        self.redo.clear();
        self.put(Direction::Undo, UndoStep::new(undo, revision));
    }

    pub(super) fn place_of(&self, revision: u32) -> StepPlace {
        let is_it = |step: &UndoStep| step.revision() == revision;
        if self.undo.last().is_some_and(is_it) {
            StepPlace::Newest
        } else if self.redo.iter().any(is_it) {
            StepPlace::Undone
        } else {
            StepPlace::Elsewhere
        }
    }

    pub(super) fn join_newest(&mut self, later: Undo) {
        if let Some(newest) = self.undo.last_mut() {
            newest.join(later);
            self.drop_oldest();
        }
    }

    pub(super) fn take(&mut self, direction: Direction) -> Option<UndoStep> {
        self.list(direction).pop()
    }

    pub(super) fn put(&mut self, direction: Direction, step: UndoStep) {
        self.list(direction).push(step);
        self.drop_oldest();
    }

    /// Fits all steps to the workbook after somebody else's changes.
    pub(super) fn go_past(&mut self, theirs: &[OthersChange], formulas: &dyn FormulaReferences) {
        go_past(&mut self.undo, theirs.to_vec(), formulas);
        go_past(&mut self.redo, theirs.to_vec(), formulas);
    }

    /// Something of the step that was taken last stays as it is. The steps behind it were
    /// made for a workbook without it.
    pub(super) fn go_past_rest(
        &mut self,
        direction: Direction,
        rest: Vec<OthersChange>,
        formulas: &dyn FormulaReferences,
    ) {
        go_past(self.list(direction), rest, formulas);
    }

    const fn list(&mut self, direction: Direction) -> &mut Vec<UndoStep> {
        match direction {
            Direction::Undo => &mut self.undo,
            Direction::Redo => &mut self.redo,
        }
    }

    /// The newest step stays even when it is larger than all of them may be.
    fn drop_oldest(&mut self) {
        let mut bytes = 0_usize;
        let kept = self
            .undo
            .iter()
            .rev()
            .enumerate()
            .take_while(|(count, step)| {
                bytes = bytes.saturating_add(step.byte_length());
                *count == 0 || (*count < self.limits.steps_max && bytes <= self.limits.bytes_max)
            });
        let kept_count = kept.count();
        self.undo.drain(..self.undo.len() - kept_count);
    }
}

fn go_past(
    steps: &mut Vec<UndoStep>,
    mut theirs: Vec<OthersChange>,
    formulas: &dyn FormulaReferences,
) {
    let mut not_fitted = steps.len();
    for step in steps.iter_mut().rev() {
        let Ok(for_step_before) = step.go_past(theirs, formulas) else {
            break;
        };
        theirs = for_step_before;
        not_fitted -= 1;
    }

    // There was no room to fit these. They would write to the wrong cells.
    steps.drain(..not_fitted);
    steps.retain(|step| !step.is_empty());
}
