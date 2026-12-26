//! What the person can undo and do again.

use std::collections::VecDeque;

use sheetwrite_document::{
    Direction, FormulaReferences, OthersChange, PassingChanges, StepLimits, UndoStep,
};

/// The newest step is the last one of each list.
#[derive(Debug, Default)]
pub(super) struct Steps {
    undo: VecDeque<UndoStep>,
    redo: VecDeque<UndoStep>,
    /// Of all steps that can be undone.
    undo_bytes: usize,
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

/// What a finished change is for the steps. Each one goes through [`Steps::take_in`], so
/// that no step is left on places that have moved.
pub(super) enum Finished {
    NewStep(UndoStep),
    /// It completes the newest step.
    RestOfNewest(UndoStep),
    /// The user can't undo it: somebody else's, or one with a special permission.
    WithoutStep(Vec<OthersChange>),
}

impl Steps {
    pub(super) fn take_in(&mut self, change: Finished, formulas: &dyn FormulaReferences) {
        match change {
            // After a new edit, nothing can be done again.
            Finished::NewStep(step) => {
                self.redo.clear();
                self.put(Direction::Undo, step);
            }
            Finished::RestOfNewest(rest) => {
                go_past(&mut self.redo, rest.what_stays(), formulas);
                if let Some(mut newest) = self.take(Direction::Undo) {
                    newest.join(rest);
                    self.put(Direction::Undo, newest);
                }
            }
            Finished::WithoutStep(done) => {
                go_past(&mut self.redo, done.clone(), formulas);
                go_past(&mut self.undo, done, formulas);
                self.count_bytes();
            }
        }
    }

    pub(super) fn place_of(&self, revision: u32) -> StepPlace {
        let is_it = |step: &UndoStep| step.revision() == revision;
        if self.undo.back().is_some_and(is_it) {
            StepPlace::Newest
        } else if self.redo.iter().any(is_it) {
            StepPlace::Undone
        } else {
            StepPlace::Elsewhere
        }
    }

    pub(super) const fn has(&self, direction: Direction) -> bool {
        match direction {
            Direction::Undo => !self.undo.is_empty(),
            Direction::Redo => !self.redo.is_empty(),
        }
    }

    pub(super) fn take(&mut self, direction: Direction) -> Option<UndoStep> {
        let step = self.list(direction).pop_back()?;
        if direction == Direction::Undo {
            self.undo_bytes -= step.byte_length();
        }
        Some(step)
    }

    pub(super) fn put(&mut self, direction: Direction, step: UndoStep) {
        if direction == Direction::Undo {
            self.undo_bytes = self.undo_bytes.saturating_add(step.byte_length());
        }
        self.list(direction).push_back(step);
        self.drop_oldest();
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
        self.count_bytes();
    }

    const fn list(&mut self, direction: Direction) -> &mut VecDeque<UndoStep> {
        match direction {
            Direction::Undo => &mut self.undo,
            Direction::Redo => &mut self.redo,
        }
    }

    fn count_bytes(&mut self) {
        let lengths = self.undo.iter().map(UndoStep::byte_length);
        self.undo_bytes = lengths.fold(0, usize::saturating_add);
    }

    /// The newest step stays even when it is larger than all of them may be.
    fn drop_oldest(&mut self) {
        while self.undo.len() > 1
            && (self.undo.len() > self.limits.steps_max || self.undo_bytes > self.limits.bytes_max)
        {
            if let Some(oldest) = self.undo.pop_front() {
                self.undo_bytes -= oldest.byte_length();
            }
        }
    }
}

fn go_past(
    steps: &mut VecDeque<UndoStep>,
    theirs: Vec<OthersChange>,
    formulas: &dyn FormulaReferences,
) {
    if theirs.is_empty() {
        return;
    }

    let mut theirs = PassingChanges::from(theirs);
    let from_newest = steps.iter_mut().rev();
    let fitted = from_newest.map_while(|step| step.go_past(&mut theirs, formulas).ok());
    let fitted_count = fitted.count();

    // These couldn't be fitted. They would write to the wrong cells.
    steps.drain(..steps.len() - fitted_count);
    steps.retain(|step| !step.is_empty());
}
