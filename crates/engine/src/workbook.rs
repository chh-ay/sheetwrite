//! A workbook as everything outside the engine sees it.

mod opened_store;
mod steps;

use sheetwrite_base::Lines;
use sheetwrite_document::{
    apply_edits, apply_undo, check_edits, later_redos_gone, nothing_left_to_undo, places_after,
    steps_lost, AllowedChange, CellBlock, Change, ChangeRefusal, ChangedCells, Direction, Document,
    Edit, EditOptions, EditResult, EditStatus, FormulasRead, NamesAround, NewIds, Opening,
    OthersChange, Permissions, Problem, RecordError, SheetArea, SheetId, StepAfter, Undo, UndoList,
    UndoOptions, UndoStep, Version,
};

use crate::shown_numbers::NumberFormatter;
use crate::store::edits::changes_in_steps::WholeEdit;
use crate::store::edits::open_workbook::{MadeEdit, OpenWorkbook};
use crate::store::row_sizes::RowSize;
use crate::store::view::{View, ViewMemory, ViewedPart};
use crate::store::CellStore;
use opened_store::OpenedStore;
use steps::{Finished, StepPlace, Steps};

/// Whoever wants to change it says what they want, never which cells to write: locks,
/// validation rules and spills then hold for every edit.
#[derive(Debug)]
pub struct Workbook {
    store: OpenedStore,
    /// Those of the person or the program that uses it.
    permissions: Permissions,
    numbers: NumberFormatter,
    /// Every change that is made here gives it the next one.
    version: Version,
    new_ids: NewIds,
    steps: Steps,
}

impl Workbook {
    #[must_use]
    pub fn new(store: CellStore, opening: Opening) -> Self {
        Self {
            store: OpenedStore::new(store),
            permissions: Permissions::default(),
            numbers: NumberFormatter::default(),
            version: Version::first(opening),
            new_ids: NewIds::new(opening),
            steps: Steps::default(),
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
    pub fn typed_content(&mut self, cells: &SheetArea) -> Result<CellBlock, ChangeRefusal> {
        self.store.bound().typed_content(cells)
    }

    /// Ends the editing and keeps the calculated cells.
    #[must_use]
    pub fn into_store(self) -> CellStore {
        self.store.into_bound()
    }

    /// The formulas of its file that can't be read here. It reads those that wait, and gives the
    /// same answer however often somebody asks.
    pub fn formula_problems(&mut self) -> Vec<Problem> {
        self.store.bound().formula_problems()
    }

    /// Reads at most `count` of the formulas that wait, for a page that must not stand still.
    /// Everything that needs them reads those that are left by itself, and the version stays. So
    /// a page calls this until all are read, also after other calls, and draws again then.
    pub fn read_formulas(&mut self, count: usize) -> FormulasRead {
        if self.store.bind_some(count) {
            FormulasRead::Some
        } else {
            FormulasRead::All(self.formula_problems())
        }
    }

    /// See [`CellStore::memory_state`], which refuses while formulas wait.
    ///
    /// # Errors
    ///
    /// Why the state can't be written now.
    pub fn memory_state(&self) -> Result<Vec<u8>, &'static str> {
        self.store.shown().memory_state()
    }

    /// See [`CellStore::memory_state_piece`].
    ///
    /// # Errors
    ///
    /// As [`Self::memory_state`].
    pub fn memory_state_piece(&self, position: usize) -> Result<Option<Vec<u8>>, &'static str> {
        self.store.shown().memory_state_piece(position)
    }

    /// Everything besides the cells. Somebody can ask for it right after opening.
    #[must_use]
    pub const fn document(&self) -> &Document {
        self.store.shown().document()
    }

    /// See [`CellStore::row_sizes`], which reads no cell.
    #[must_use]
    pub fn row_sizes(&self, sheet_id: &SheetId) -> Vec<(Lines, RowSize)> {
        self.store.shown().row_sizes(sheet_id)
    }

    /// The rows and columns of a sheet, 0 when there is no such sheet. Reads no cell either.
    #[must_use]
    pub fn size_of_sheet(&self, sheet: u32) -> [usize; 2] {
        let store = self.store.shown();
        [store.row_count(sheet), store.col_count(sheet)]
    }

    /// The objects of one type on a sheet as a JSON list; `None` for a type or a sheet that
    /// doesn't exist. Reads no cell, so somebody can ask right after opening.
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        self.store.shown().sheet_objects(sheet, object_type)
    }

    fn edit_and_see(
        &mut self,
        edits: Vec<Edit>,
        options: &EditOptions,
        see: impl FnOnce(&Undo),
    ) -> EditResult {
        if self.completes_undone(options) {
            return EditResult::unchanged(self.version);
        }
        let completed = options.completes.map(|first| self.steps.place_of(first));
        let names_before = self.store.bound().document().all_names();

        let (mut result, made) = self.open(
            |new_ids| WholeEdit::New(new_ids),
            |workbook| apply_edits(edits, workbook, options),
        );
        if let Some(MadeEdit {
            changes,
            undo_list,
            version,
        }) = made
        {
            see(&changes.undo);
            result.moves = changes.undo.moves_made();
            result.tabs_before = Some(names_before.tabs.clone());
            let step = UndoStep::new(changes.undo, version).between(NamesAround {
                before: names_before,
                after: self.store.bound().document().all_names(),
            });
            let finished = match (undo_list, completed) {
                (UndoList::Added, None) => Finished::NewStep(step),
                (UndoList::Added, Some(StepPlace::Newest)) => Finished::RestOfNewest(step),
                (UndoList::Added, Some(StepPlace::Undone | StepPlace::Elsewhere))
                | (UndoList::LeftOut, _) => Finished::WithoutStep(step.what_stays()),
            };
            let formulas = self.store.bound().object_formulas();
            let lost = self.steps.take_in(finished, &formulas);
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
            return EditResult::unchanged(self.version);
        }

        self.open(
            |new_ids| WholeEdit::New(new_ids),
            |workbook| check_edits(edits, workbook, options),
        )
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
            return EditResult::unchanged(self.version);
        };
        let names_before = self.store.bound().document().all_names();
        let version_before = self.version;

        let ((mut result, after), made) = self.open(
            |_| WholeEdit::MadeBefore,
            |workbook| apply_undo(&step, workbook, options),
        );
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
                && !(step.has_met_others() && self.store.bound().is_already(&own.changes.undo))
        });
        if changed.is_none() {
            self.version = version_before;
            result.version = version_before;
        }
        if changed.is_none() && result.status == EditStatus::Changed {
            result.status = EditStatus::Unchanged;
            result.written_cells.clear();
            if result.problems.is_empty() {
                result.problems.push(nothing_left_to_undo().as_warning());
            }
        }
        if let Some(MadeEdit { changes, .. }) = changed {
            result.moves = changes.undo.moves_made();
            result.tabs_before = Some(names_before.tabs.clone());
            let (back, step_back) = match direction {
                Direction::Undo => (Direction::Redo, step.redo(changes.undo)),
                Direction::Redo => (Direction::Undo, UndoStep::new(changes.undo, step.version())),
            };
            let names = NamesAround {
                before: names_before,
                after: self.store.bound().document().all_names(),
            };
            self.steps.put(back, step_back.between(names));
        }
        let formulas = self.store.bound().object_formulas();
        let lost = self.steps.go_past_rest(direction, stays, &formulas);
        result.problems.extend(lost.map(steps_lost));

        result
    }

    /// The result of an edit, an undo or a redo as JSON. With `places` of a grid, it says where
    /// they are now, unless nothing has moved: see [`sheetwrite_document::places_after`]. If
    /// they can't be read, it has a `placesError` in their place. Ask before the next edit.
    #[must_use]
    pub fn result_to_json(&self, result: &EditResult, places: Option<&str>) -> String {
        let now = places.and_then(|own| self.places_after(own, result));
        result.to_json(now.as_ref())
    }

    fn places_after(
        &self,
        places: &str,
        result: &EditResult,
    ) -> Option<Result<String, RecordError>> {
        let now = self.store.shown().document().tabs();
        let before = result.tabs_before.as_ref().unwrap_or(now);
        places_after(places, &result.moves, before, now)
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
        let theirs = OthersChange::of_all(&changes, self.document().tabs());

        let mut steps = self.store.bound().changes_in_steps(WholeEdit::MadeBefore);
        steps.make(changes.into_iter().map(AllowedChange::confirmed).collect())?;
        steps.finish()?;
        self.version = self.version.next();

        let finished = Finished::WithoutStep(theirs);
        let formulas = self.store.bound().object_formulas();
        let lost = self.steps.take_in(finished, &formulas);
        Ok(lost.map(steps_lost))
    }

    fn open<T>(
        &mut self,
        whole: impl FnOnce(&NewIds) -> WholeEdit<'_>,
        then: impl FnOnce(OpenWorkbook<'_>) -> T,
    ) -> (T, Option<MadeEdit>) {
        let numbers = &self.numbers;
        let read_typing = |locale: &str| numbers.text_reader(locale).boxed();

        let mut made = None;
        let answer = then(OpenWorkbook::new(
            self.store.bound().changes_in_steps(whole(&self.new_ids)),
            self.version,
            &self.permissions,
            &self.new_ids,
            &read_typing,
            &mut made,
        ));
        if let Some(edit) = &made {
            self.version = edit.version;
        }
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
        let locales = self.numbers.locales();
        self.store.shown().view(parts, locales, memory)
    }

    /// An edit can name the one it was planned for.
    #[must_use]
    pub const fn version(&self) -> Version {
        self.version
    }

    /// For questions of today's calls. [`Self::view`] shows cells before that.
    ///
    /// # Panics
    ///
    /// While formulas of a file wait: their cells would look like plain values.
    #[must_use]
    pub fn store(&self) -> &CellStore {
        let store = self.store.shown();
        assert!(
            !store.has_unread_formulas(),
            "an old call can't tell a formula that waits from a plain value, so read them first"
        );
        store
    }

    /// For the calls that change cells past [`Self::edit`]. Each of them goes when an
    /// edit replaces it, and this function with the last one. They don't give the workbook
    /// another version, so nobody may mix them with edits.
    pub fn store_for_old_calls(&mut self) -> &mut CellStore {
        self.store.bound()
    }

    /// Frees it here, so that no other crate compiles the code for that again.
    #[inline(never)]
    pub fn free(self) {}
}

#[cfg(test)]
mod tests;
