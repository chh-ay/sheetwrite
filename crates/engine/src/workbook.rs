//! A workbook as everything outside the engine sees it.

mod sent_edits;
mod steps;

use sheetwrite_document::{
    apply_edits, apply_undo, check_edits, later_redos_gone, nothing_left_to_undo, steps_lost,
    AllowedChange, CellBlock, ChangeRefusal, ChangedCells, ConfirmedEdit, Direction, Edit,
    EditKind, EditOptions, EditResult, EditStatus, OthersChange, Permissions, Problem, SheetArea,
    StepAfter, StyleTable, Undo, UndoList, UndoOptions, UndoStep,
};

use crate::shown_numbers::NumberFormatter;
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::open_workbook::{MadeEdit, OpenWorkbook};
use crate::store::view::{View, ViewMemory, ViewedPart};
use crate::store::CellStore;
pub use sent_edits::SentEdit;
use sent_edits::SentEdits;
use steps::{Finished, StepPlace, Steps};

/// Whoever wants to change it says what they want, never which cells to write: locks,
/// validation rules and spills then hold for every edit.
#[derive(Debug)]
pub struct Workbook {
    store: CellStore,
    /// Those of the person or the program that uses it.
    permissions: Permissions,
    numbers: NumberFormatter,
    steps: Steps,
    /// `None` as long as nobody else works in the workbook.
    sent: Option<SentEdits>,
}

impl Workbook {
    #[must_use]
    pub fn new(store: CellStore) -> Self {
        Self {
            store,
            permissions: Permissions::default(),
            numbers: NumberFormatter::default(),
            steps: Steps::default(),
            sent: None,
        }
    }

    /// From now on, keeps each edit, undo and redo for others, until
    /// [`Self::forget_edits`] drops it.
    pub fn keep_edits(&mut self) {
        self.sent.get_or_insert_default();
    }

    /// What was made after this local revision, in the form that others read with
    /// [`ConfirmedEdit::from_bytes`]. Empty unless [`Self::keep_edits`] was called. What
    /// couldn't be told to others is refused and not made, so nothing is missing here.
    ///
    /// Each is given as it was made. One that somebody else's edit has come before must not be
    /// sent: it isn't carried past that one yet.
    #[must_use]
    pub fn edits_after(&self, local_revision: u32) -> Vec<SentEdit> {
        let kept = self.sent.iter();
        kept.flat_map(|all| all.after(local_revision, &self.store.styles))
            .collect()
    }

    /// Drops what was made up to this local revision, because the server has it.
    pub fn forget_edits(&mut self, until: u32) {
        if let Some(kept) = &mut self.sent {
            kept.forget(until);
        }
    }

    fn keep_for_others(&mut self, kind: EditKind, made: &mut MadeEdit, local_revision: u32) {
        if let Some((kept, changes)) = self.sent.as_mut().zip(made.changes.sent.take()) {
            kept.add(kind, local_revision, changes);
        }
    }

    /// Makes all the edits, or none of them when one is refused.
    pub fn edit(&mut self, edits: Vec<Edit>, options: &EditOptions) -> EditResult {
        self.edit_and_see(edits, options, |_| ())
    }

    /// As [`Self::edit`], for a host that keeps the cells in another form, such as a file.
    /// [`Self::typed_content`] gives it what the edited cells hold then.
    pub fn edit_cells(
        &mut self,
        edits: Vec<Edit>,
        options: &EditOptions,
    ) -> (EditResult, ChangedCells) {
        let mut edited = ChangedCells::default();
        let result = self.edit_and_see(edits, options, |undo| edited = undo.changed_cells());
        (result, edited)
    }

    /// What was typed into the cells. One that a formula elsewhere fills is blank.
    ///
    /// # Errors
    ///
    /// When there is no such sheet, or no memory for so many cells at once.
    pub fn typed_content(&self, cells: &SheetArea) -> Result<CellBlock, ChangeRefusal> {
        self.store.typed_content(cells)
    }

    /// Ends the editing and keeps the calculated cells.
    #[must_use]
    pub fn into_store(self) -> CellStore {
        self.store
    }

    fn edit_and_see(
        &mut self,
        edits: Vec<Edit>,
        options: &EditOptions,
        see: impl FnOnce(&Undo),
    ) -> EditResult {
        if self.completes_undone(options) {
            return EditResult::unchanged(self.store.local_revision());
        }
        let completed = options.completes.map(|first| self.steps.place_of(first));

        let (mut result, edit) = self.open(WholeEdit::New, |workbook| {
            apply_edits(edits, workbook, options)
        });
        if let Some(mut made) = edit {
            self.keep_for_others(EditKind::Edit, &mut made, result.local_revision);
            let MadeEdit { changes, undo_list } = made;
            see(&changes.undo);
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
            StepAfter::Dropped
                if direction == Direction::Redo && result.status == EditStatus::Refused =>
            {
                if self.steps.forget_redos() {
                    result.problems.push(later_redos_gone());
                }
                return result;
            }
            StepAfter::Dropped => step.what_stays(),
            StepAfter::Made { left_out } => {
                let stays = [OthersChange::cells(left_out), step.moved_by_others()];
                stays.into_iter().filter(|own| !own.is_empty()).collect()
            }
        };
        // What wrote only what was there already is nothing to do again.
        let changed = made.filter(|own| {
            result.status != EditStatus::Unchanged
                && !(step.has_met_others() && self.store.is_already(&own.changes.undo))
        });
        if changed.is_none() && result.status == EditStatus::Changed {
            result.status = EditStatus::Unchanged;
            result.written_cells.clear();
            if result.problems.is_empty() {
                result.problems.push(nothing_left_to_undo().as_warning());
            }
        }
        if let Some(mut made) = changed {
            let kind = match direction {
                Direction::Undo => EditKind::Undo,
                Direction::Redo => EditKind::Redo,
            };
            self.keep_for_others(kind, &mut made, result.local_revision);
            let changes = made.changes;
            let (back, step_back) = match direction {
                Direction::Undo => (Direction::Redo, step.redo(changes.undo)),
                Direction::Redo => (
                    Direction::Undo,
                    UndoStep::new(changes.undo, step.revision()),
                ),
            };
            self.steps.put(back, step_back);
        }
        let formulas = self.store.object_formulas();
        let lost = self.steps.go_past_rest(direction, stays, &formulas);
        result.problems.extend(lost.map(steps_lost));

        result
    }

    /// Makes somebody's edit that the server has confirmed, all of it or nothing. No lock
    /// stops it, and it isn't the person's to undo: the steps go past it. Returns what the
    /// person has to hear when some of them couldn't.
    ///
    /// # Errors
    ///
    /// Why it can't be made.
    pub fn make_confirmed_edit(
        &mut self,
        edit: ConfirmedEdit,
    ) -> Result<Option<Problem>, ChangeRefusal> {
        self.make_allowed(|styles| edit.into_allowed(styles))
    }

    /// As [`Self::make_confirmed_edit`], for tests about what somebody else has changed.
    #[cfg(test)]
    pub(crate) fn make_confirmed(
        &mut self,
        changes: Vec<sheetwrite_document::Change>,
    ) -> Result<Option<Problem>, ChangeRefusal> {
        let allowed = changes.into_iter().map(AllowedChange::confirmed).collect();
        self.make_allowed(|_| allowed)
    }

    fn make_allowed(
        &mut self,
        allowed: impl FnOnce(&mut StyleTable) -> Vec<AllowedChange>,
    ) -> Result<Option<Problem>, ChangeRefusal> {
        let mut steps = self.store.changes_in_steps(WholeEdit::MadeBefore);
        let changes = allowed(steps.styles());
        let each = changes.iter().map(AllowedChange::change);
        let theirs: Vec<_> = each.flat_map(OthersChange::of).collect();
        steps.make(changes)?;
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
        let read_typing = |locale: &str| numbers.text_reader(locale).boxed();

        let mut made = None;
        let mut steps = self.store.changes_in_steps(whole);
        if self.sent.is_some() {
            steps.keep_for_others();
        }
        let answer = then(OpenWorkbook::new(
            steps,
            &self.permissions,
            &read_typing,
            &mut made,
        ));
        (answer, made)
    }

    /// What somebody sees in each of these parts, such as the panes of a grid. A calculation
    /// doesn't say yet which cells are unfinished: a cell that waits says so itself, and the
    /// whole answer will once formulas know what they wait for.
    ///
    /// # Errors
    ///
    /// A sheet that doesn't exist, or too many cells.
    pub fn view(
        &self,
        parts: &[ViewedPart],
        memory: &mut ViewMemory,
    ) -> Result<Vec<View<'_>>, Problem> {
        self.store.view(parts, self.numbers.locales(), memory)
    }

    /// Counts the changes made here. An edit can name the one it was planned for.
    #[must_use]
    pub const fn local_revision(&self) -> u32 {
        self.store.local_revision()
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
