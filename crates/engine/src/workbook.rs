//! A workbook as everything outside the engine sees it.

mod steps;

use rustc_hash::FxHashMap;
use sheetwrite_base::Axis;
use sheetwrite_document::{
    apply_edits, apply_restore, apply_undo, check_edits, steps_lost, AllowedChange, Change,
    ChangeRefusal, Direction, Edit, EditOptions, EditResult, KeptLines, OthersChange, Permissions,
    Problem, SheetId, StepAfter, UndoList, UndoOptions, UndoStep,
};

use crate::shown_numbers::NumberFormatter;
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::open_workbook::{MadeEdit, OpenWorkbook};
use crate::store::edits::restored_version::RestoredVersion;
use crate::store::CellStore;
use steps::{Finished, StepPlace, Steps};

/// Of a sheet, the rows or columns that both versions have. Only a hint: without it, or with a
/// wrong one, a restore writes more cells and gives the same.
pub type KeptLinesOfSheets = FxHashMap<(SheetId, Axis), Vec<KeptLines>>;

/// Whoever wants to change it says what they want, never which cells to write: locks,
/// validation rules and spills then hold for every edit.
#[derive(Debug)]
pub struct Workbook {
    store: CellStore,
    /// Those of the person or the program that uses it.
    permissions: Permissions,
    numbers: NumberFormatter,
    steps: Steps,
}

impl Workbook {
    #[must_use]
    pub fn new(store: CellStore) -> Self {
        Self {
            store,
            permissions: Permissions::default(),
            numbers: NumberFormatter::default(),
            steps: Steps::default(),
        }
    }

    /// Makes all the edits, or none of them when one is refused.
    pub fn edit(&mut self, edits: Vec<Edit>, options: &EditOptions) -> EditResult {
        if self.completes_undone(options) {
            return EditResult::unchanged(self.store.local_revision());
        }
        let completed = options.completes.map(|first| self.steps.place_of(first));

        let (mut result, made) = self.open(WholeEdit::New, |workbook| {
            apply_edits(edits, workbook, options)
        });
        if let Some(MadeEdit { changes, undo_list }) = made {
            let step = UndoStep::new(changes.undo, result.local_revision);
            let finished = match (undo_list, completed) {
                (UndoList::Added, None) => Finished::NewStep(step),
                (UndoList::Added, Some(StepPlace::Newest)) => Finished::RestOfNewest(step),
                (UndoList::Added, Some(StepPlace::Undone | StepPlace::Elsewhere))
                | (UndoList::LeftOut, _) => Finished::WithoutStep(step.what_stays()),
            };
            let lost = self.steps.take_in(finished, &self.store.object_formulas());
            result.problems.extend(lost.map(steps_lost));
        }

        result
    }

    fn completes_undone(&self, options: &EditOptions) -> bool {
        options
            .completes
            .is_some_and(|first| self.steps.place_of(first) == StepPlace::Undone)
    }

    /// Says what [`Self::edit`] would do. It takes `&mut self` because a lock can need a
    /// result that isn't calculated yet.
    pub fn check(&mut self, edits: Vec<Edit>, options: &EditOptions) -> EditResult {
        if self.completes_undone(options) {
            return EditResult::unchanged(self.store.local_revision());
        }

        self.open(WholeEdit::New, |workbook| {
            check_edits(edits, workbook, options)
        })
        .0
    }

    /// Takes back the person's last edit, whatever was closed already when it was made. Cells
    /// that somebody has closed since stay as they are. A step that can't be made any more
    /// goes, so that the ones before it can be reached.
    pub fn undo(&mut self, options: &UndoOptions) -> EditResult {
        self.take_step(Direction::Undo, options)
    }

    /// Makes again what [`Self::undo`] took back last.
    pub fn redo(&mut self, options: &UndoOptions) -> EditResult {
        self.take_step(Direction::Redo, options)
    }

    /// Makes the workbook what `version` is, as one edit that can be undone. When something
    /// differs that can't be brought back yet, or that a lock closes, nothing is changed.
    pub fn restore(
        &mut self,
        version: &Self,
        kept: &KeptLinesOfSheets,
        options: &UndoOptions,
    ) -> EditResult {
        let older = RestoredVersion {
            store: &version.store,
            kept,
        };
        // Its spills have their marks from the older version already.
        let (mut result, made) = self.open(WholeEdit::MadeBefore, |workbook| {
            apply_restore(&older, workbook, options)
        });
        if let Some(MadeEdit { changes, .. }) = made {
            let finished = Finished::NewStep(UndoStep::new(changes.undo, result.local_revision));
            let lost = self.steps.take_in(finished, &self.store.object_formulas());
            result.problems.extend(lost.map(steps_lost));
        }

        result
    }

    /// Whether there is a step to take back. A lock can still refuse it.
    #[must_use]
    pub const fn can_undo(&self) -> bool {
        self.steps.has(Direction::Undo)
    }

    /// As [`Self::can_undo`], for [`Self::redo`].
    #[must_use]
    pub const fn can_redo(&self) -> bool {
        self.steps.has(Direction::Redo)
    }

    fn take_step(&mut self, direction: Direction, options: &UndoOptions) -> EditResult {
        let Some(step) = self.steps.take(direction) else {
            return EditResult::unchanged(self.store.local_revision());
        };

        let ((mut result, after), made) = self.open(WholeEdit::MadeBefore, |workbook| {
            apply_undo(&step, workbook, options)
        });
        let stays = match after {
            StepAfter::Kept => {
                self.steps.put(direction, step);
                return result;
            }
            StepAfter::Dropped => step.what_stays(),
            StepAfter::Made { left_out } if left_out.is_empty() => Vec::new(),
            StepAfter::Made { left_out } => vec![OthersChange::cells(left_out)],
        };
        if let Some(MadeEdit { changes, .. }) = made {
            let back = match direction {
                Direction::Undo => Direction::Redo,
                Direction::Redo => Direction::Undo,
            };
            let step_back = UndoStep::new(changes.undo, step.revision());
            self.steps.put(back, step_back);
        }
        let formulas = self.store.object_formulas();
        let lost = self.steps.go_past_rest(direction, stays, &formulas);
        result.problems.extend(lost.map(steps_lost));

        result
    }

    /// Makes what the server has confirmed, all of it or nothing. No lock stops it, and it
    /// isn't the person's to undo: the steps go past it. Returns what the person has to hear
    /// when some of them couldn't.
    ///
    /// # Errors
    ///
    /// Why it can't be made.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the sync with the server is the first caller")
    )]
    pub(crate) fn make_confirmed(
        &mut self,
        changes: Vec<Change>,
    ) -> Result<Option<Problem>, ChangeRefusal> {
        let theirs: Vec<_> = changes.iter().flat_map(OthersChange::of).collect();

        let mut steps = self.store.changes_in_steps(WholeEdit::MadeBefore);
        steps.make(changes.into_iter().map(AllowedChange::confirmed).collect())?;
        steps.finish()?;

        let finished = Finished::WithoutStep(theirs);
        let lost = self.steps.take_in(finished, &self.store.object_formulas());
        Ok(lost.map(steps_lost))
    }

    fn open<T>(
        &mut self,
        whole: WholeEdit,
        then: impl FnOnce(OpenWorkbook<'_>) -> T,
    ) -> (T, Option<MadeEdit>) {
        let numbers = &self.numbers;
        let read_typing = |text: &str, cell_format: Option<&str>, locale: &str| {
            numbers.typed_input(text, cell_format, locale)
        };

        let mut made = None;
        let answer = then(OpenWorkbook::new(
            &mut self.store,
            whole,
            &self.permissions,
            &read_typing,
            &mut made,
        ));
        (answer, made)
    }

    #[must_use]
    pub const fn store(&self) -> &CellStore {
        &self.store
    }

    /// For the calls that change cells past [`Self::edit`]. Each of them goes when an
    /// edit replaces it, and this function with the last one.
    pub const fn store_for_old_calls(&mut self) -> &mut CellStore {
        &mut self.store
    }

    /// Frees it here, so that no other crate compiles the code for that again.
    #[inline(never)]
    pub fn free(self) {}
}

#[cfg(test)]
mod tests;
