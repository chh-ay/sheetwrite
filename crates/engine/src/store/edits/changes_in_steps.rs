//! One edit that is made in steps, because a later part depends on what the earlier
//! ones did, and that can be taken back until it is finished.

use std::collections::BTreeSet;
use std::iter::from_fn;

use sheetwrite_document::{
    AllowedChange, Change, ChangeRefusal, DocumentChanges, MadeBy, NewIds, ObjectChanges,
    ObjectKey, ObjectPatch, SheetId, Undo,
};

use super::carried_along::CarriedAlong;
use super::header_names::NamedHeaders;
use super::made_changes::{no_memory, MadeChanges};
use super::room::UnsavedLimit;
use super::structural_changes::make_next;
use crate::eval::{RandomSource, SpillHolderChange};
use crate::formula_slots::{ChangedFormulas, FormulaId};
use crate::graph::{DirtyRect, DirtyState};
use crate::store::tables::WithoutTable;
use crate::store::CellStore;
use crate::types::AbsCellKey;

/// Whether the whole is a new edit of this person, whoever made its single changes: an
/// arrival puts this person's waiting edits on again, and they have their marks already.
#[derive(Clone, Copy, Debug)]
pub(crate) enum WholeEdit<'s> {
    /// When two spills want one cell, the one that held it before keeps it, and the edit
    /// gets the mark that tells the others, with a new id.
    New(&'s NewIds),
    MadeBefore,
}

/// Makes one edit out of several lists of changes: one revision, one undo, one
/// report. Dropping it takes everything back, so an error between two steps leaves no
/// half of an edit.
#[must_use = "dropping it takes the changes back"]
pub(crate) struct ChangesInSteps<'s> {
    store: &'s mut CellStore,
    whole: WholeEdit<'s>,
    revision: u64,
    /// The first step first.
    undo_of_steps: Vec<UndoOfStep>,
    /// `None` once the edit is finished.
    before: Option<BeforeSteps>,
}

struct UndoOfStep {
    changes: Vec<Change>,
    names: Option<DocumentChanges>,
    formulas: ChangedFormulas,
    /// For a step that moved cells.
    carried: Option<CarriedAlong>,
}

struct MadePart {
    undo: Vec<Change>,
    /// The names that table columns had, for taking the step back. An undo works them
    /// out from its cells, because somebody can have taken a name in the meantime.
    names: Option<DocumentChanges>,
}

/// What the changes back don't restore. Cells, spills and pivots note their old state
/// themselves when it changes, so that an edit doesn't pay for all of them.
struct BeforeSteps {
    /// Of each sheet, the cells that waited for a calculation already. The edit
    /// calculates them, so there are never more than it has to do.
    waiting: Vec<DirtyState>,
    circular: Vec<AbsCellKey>,
    spill_loops: Vec<Vec<AbsCellKey>>,
    circular_revision: u32,
    random_state: u64,
    spill_holder_changes: Vec<SpillHolderChange>,
    moved_merges: Vec<(SheetId, DirtyRect)>,
    /// Planning an edit gives numbers to new styles.
    style_count: usize,
}

impl CellStore {
    /// Begins an edit whose parts are made with [`ChangesInSteps::make`].
    pub(crate) fn changes_in_steps<'s>(&'s mut self, whole: WholeEdit<'s>) -> ChangesInSteps<'s> {
        let before = BeforeSteps::of(self);
        self.keep_unsaved_cells();
        for sheet in &mut self.sheets {
            sheet.cells.note_replaced_results();
            sheet.spill.note_changes();
        }
        if let Some(registry) = self.pivots.as_deref_mut() {
            registry.note_changes();
        }

        // Its writes pass the limit of unsaved cells, which is asked at the end.
        let revision = self.begin_history_step();
        ChangesInSteps {
            store: self,
            whole,
            revision,
            undo_of_steps: Vec::new(),
            before: Some(before),
        }
    }
}

impl CellStore {
    fn take_names_back(&mut self, names: Option<DocumentChanges>) {
        if let Some(before) = names {
            let taken_back = self.change_document(before, MadeBy::Undo, WithoutTable::ItsCells);
            debug_assert!(taken_back.is_ok(), "the tables were like this before");
        }
    }
}

impl std::fmt::Debug for ChangesInSteps<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChangesInSteps")
            .field("whole", &self.whole)
            .field("revision", &self.revision)
            .field("step_count", &self.undo_of_steps.len())
            .finish_non_exhaustive()
    }
}

impl ChangesInSteps<'_> {
    /// Makes all the changes, or none of them. It doesn't calculate: that happens
    /// when [`Self::calculated_store`] or [`Self::finish`] asks for it. A step may
    /// pass the limit of unsaved cells, which counts for the whole edit.
    ///
    /// # Errors
    ///
    /// Why nothing was changed. The steps before stay as they are.
    pub(crate) fn make(&mut self, allowed: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        self.all_or_none(|steps| {
            let mut left = allowed.into_iter().peekable();
            while let Some(first) = left.next() {
                let made_by = first.made_by();
                let mut alike = Vec::with_capacity(left.len() + 1);
                alike.push(first.into_change());
                let others = from_fn(|| left.next_if(|next| next.made_by() == made_by));
                alike.extend(others.map(AllowedChange::into_change));
                steps.make_parts(&alike, made_by)?;
            }

            Ok(())
        })
    }

    /// Makes an undo or a redo that nobody has judged, to ask what it would do. It may do
    /// what an edit may not: a row that was moved into a table can leave it again.
    ///
    /// # Errors
    ///
    /// Why nothing was changed.
    pub(crate) fn try_undo(&mut self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        self.all_or_none(|steps| steps.make_parts(changes, MadeBy::Undo))
    }

    fn all_or_none(
        &mut self,
        make: impl FnOnce(&mut Self) -> Result<(), ChangeRefusal>,
    ) -> Result<(), ChangeRefusal> {
        let steps_before = self.undo_of_steps.len();
        let made = make(self);
        if made.is_err() {
            self.take_back_to(steps_before);
        }

        made
    }

    /// The changes after a move are written in the places that it leaves.
    fn make_parts(&mut self, changes: &[Change], made_by: MadeBy) -> Result<(), ChangeRefusal> {
        let mut left = changes;
        while let [first, ..] = left {
            let next = make_next(left, |part| self.make_part(part, made_by))?;
            self.undo_of_steps.push(next.made);
            self.name_headers_after_cut(first, made_by)?;
            left = next.rest;
        }

        Ok(())
    }

    /// Makes one part of [`make_next`].
    fn make_part(&mut self, part: &[Change], made_by: MadeBy) -> Result<UndoOfStep, ChangeRefusal> {
        let Some(change) = part.first().filter(|change| change.is_structural()) else {
            return self.make_step(None, |steps| steps.write_all(part, made_by));
        };

        let carried = change.moves_cells().then(|| CarriedAlong::of(self.store));
        self.make_step(carried, |steps| {
            steps.store.note_results_before_move(change);
            let undo = steps.store.make_structural_part(part, made_by)?;
            Ok(MadePart { undo, names: None })
        })
    }

    /// A cut can empty header cells, or bring other contents into them.
    fn name_headers_after_cut(
        &mut self,
        change: &Change,
        made_by: MadeBy,
    ) -> Result<(), ChangeRefusal> {
        let headers = self.store.headers_after_cut(change).map_err(no_memory)?;
        let named = self.store.headers_named_by(&headers).map_err(no_memory)?;
        if named.tables.is_empty() && named.cells.is_empty() {
            return Ok(());
        }

        let step = self.make_step(None, |steps| steps.write_with_names(&[], named, made_by))?;
        self.undo_of_steps.push(step);
        Ok(())
    }

    fn make_step(
        &mut self,
        carried: Option<CarriedAlong>,
        make: impl FnOnce(&mut Self) -> Result<MadePart, ChangeRefusal>,
    ) -> Result<UndoOfStep, ChangeRefusal> {
        self.store.formula_slots.begin_saving(std::iter::empty());
        let made = make(self);
        let formulas = self.store.formula_slots.end_saving();

        match made {
            Ok(MadePart { undo, names }) => Ok(UndoOfStep {
                changes: undo,
                names,
                formulas,
                carried,
            }),
            Err(refusal) => {
                // A sort can be refused at its second part, after the first was made.
                self.store.restore_formulas(formulas.before);
                Err(refusal)
            }
        }
    }

    fn write_all(
        &mut self,
        changes: &[Change],
        made_by: MadeBy,
    ) -> Result<MadePart, ChangeRefusal> {
        let named = self.store.headers_named_by(changes).map_err(no_memory)?;
        self.write_with_names(changes, named, made_by)
    }

    fn write_with_names(
        &mut self,
        changes: &[Change],
        NamedHeaders { tables, cells }: NamedHeaders,
        made_by: MadeBy,
    ) -> Result<MadePart, ChangeRefusal> {
        let all = changes.iter().chain(&cells);
        let checked = self.store.checked(all, UnsavedLimit::OfWholeEdit)?;
        let undo = self.store.changes_back(&checked)?;
        self.store.note_results_of(&checked);

        // Before the cells: a formula beside a new header means the new name.
        let renamed = ObjectChanges::new(tables).filter(|list| !list.is_empty());
        let made = renamed
            .map(|list| {
                self.store
                    .change_document(list.into(), made_by, WithoutTable::ItsCells)
            })
            .transpose()
            .map_err(ChangeRefusal::Document)?;
        // Formulas follow a new name there and back.
        let names = made.map(|undo| undo.changes);
        if let Err(refusal) = self.store.write_checked(&checked, self.revision) {
            self.store.take_names_back(names);
            return Err(refusal);
        }

        Ok(MadePart { undo, names })
    }

    pub(crate) const fn step_count(&self) -> usize {
        self.undo_of_steps.len()
    }

    /// Leaves only the first `step_count` steps.
    pub(crate) fn take_back_to(&mut self, step_count: usize) {
        for step in self.undo_of_steps.drain(step_count..).rev() {
            let ChangedFormulas {
                before,
                places_after,
            } = step.formulas;
            let CellStore {
                sheets,
                formula_slots,
                ..
            } = &mut *self.store;
            let ids = places_after.into_iter();
            formula_slots
                .begin_saving(ids.filter_map(|key| sheets[key.sheet].formulas.id(key.local())));

            self.store.take_names_back(step.names);
            self.store.write_back(&step.changes);
            let changed_on_the_way = self.store.formula_slots.end_saving().before;
            if let Some(carried) = step.carried {
                carried.restore(self.store);
            }

            // In place of what the way back made of them.
            self.store.restore_formulas(changed_on_the_way);
            self.store.restore_formulas(before);
        }
    }

    /// The store with the steps so far. Results can be out of date.
    #[must_use]
    pub(crate) const fn store(&self) -> &CellStore {
        self.store
    }

    /// The store with the results of the steps so far. For questions that try a value
    /// in a cell and put the old one back.
    pub(crate) fn calculated_store(&mut self) -> &mut CellStore {
        match self.whole {
            WholeEdit::New(_) => self
                .store
                .keeping_spill_holders(CellStore::recompute_changed),
            WholeEdit::MadeBefore => self.store.recompute_changed(),
        }
        self.store
    }

    /// The objects that the steps changed. Those that only followed moved cells aren't all
    /// among them.
    fn changed_objects(&self) -> BTreeSet<ObjectKey> {
        let changes = self.undo_of_steps.iter().flat_map(|step| &step.changes);
        let mut keys = BTreeSet::new();
        for change in changes {
            if let Change::Document(undo) | Change::FollowedObjects(undo) = change {
                keys.extend(undo.objects.iter().map(|(key, _)| key.clone()));
                keys.extend(undo.patches.iter().map(ObjectPatch::key));
            }
        }
        keys
    }

    fn add_marks(&mut self) -> Result<Option<Change>, ChangeRefusal> {
        let WholeEdit::New(new_ids) = self.whole else {
            return Ok(None);
        };
        if !self.store.knows_all_spills() {
            return Ok(None);
        }

        let marks = self.calculated_store().marks_of_own_edit(new_ids)?;
        let added = marks.map(|changes| Change::Document(changes.into()));
        self.all_or_none(|steps| steps.make_parts(added.as_slice(), MadeBy::ThisPerson))?;
        Ok(added)
    }

    /// Whether the edit could be finished as it is now.
    ///
    /// # Errors
    ///
    /// When it leaves more unsaved cells than a sheet may have.
    pub(crate) fn check_limits(&self) -> Result<(), ChangeRefusal> {
        self.store
            .check_unsaved_limit()
            .map_err(ChangeRefusal::NoRoom)
    }

    /// Calculates what the steps changed and keeps it.
    ///
    /// # Errors
    ///
    /// Those of [`Self::check_limits`], or when the document refuses a mark. The steps
    /// are taken back then.
    pub(crate) fn finish(mut self) -> Result<MadeChanges, ChangeRefusal> {
        self.check_limits()?;
        let added = self.add_marks()?;
        self.before = None;
        self.store.stop_noting();
        self.store.commit_sources();

        let objects = self.store.document().objects();
        let changed_objects = objects.as_changes(self.changed_objects());
        let steps = std::mem::take(&mut self.undo_of_steps);
        Ok(MadeChanges {
            undo: Undo::new(
                steps
                    .into_iter()
                    .rev()
                    .flat_map(|step| step.changes)
                    .collect(),
            ),
            added,
            changed_objects,
            revision: self.revision,
        })
    }

    /// Leaves the store as it was before the first step, results included. Nothing is
    /// calculated or reported.
    pub(crate) fn take_back(self) {
        // Dropping it does that.
    }
}

impl Drop for ChangesInSteps<'_> {
    fn drop(&mut self) {
        let Some(before) = self.before.take() else {
            return;
        };

        self.take_back_to(0);
        for sheet in &mut self.store.sheets {
            sheet.cells.restore_replaced_results();
            sheet.spill.restore_changes();
        }
        if let Some(registry) = self.store.pivots.as_deref_mut() {
            registry.restore_changes();
        }
        before.restore(self.store);
        self.store.restore_unsaved_cells();
        self.store.drop_mutation(self.revision);
    }
}

impl BeforeSteps {
    fn of(store: &CellStore) -> Self {
        let sheets = store.sheets.iter();
        let circular = store.circular.formulas().ids();
        let places = |ids: &[FormulaId]| {
            let found = ids
                .iter()
                .filter_map(|&id| store.formula_slots.location(id));
            found.collect()
        };

        Self {
            waiting: sheets.map(|sheet| sheet.formulas.dirty().clone()).collect(),
            circular: circular
                .filter_map(|id| store.formula_slots.location(id))
                .collect(),
            spill_loops: store
                .circular
                .spill_loops()
                .iter()
                .map(|ids| places(ids))
                .collect(),
            circular_revision: store.circular.revision(),
            random_state: store.random.state(),
            spill_holder_changes: store.spill_holder_changes.clone(),
            moved_merges: store.objects.moved_merges.clone(),
            style_count: store.styles.count(),
        }
    }

    fn restore(self, store: &mut CellStore) {
        for (sheet, waiting) in store.sheets.iter_mut().zip(self.waiting) {
            sheet.formulas.set_dirty(waiting);
        }

        // A formula that was put back has a new id.
        let sheets = &store.sheets;
        let id_at = |key: AbsCellKey| sheets[key.sheet].formulas.id(key.local());
        let ids = self.circular.into_iter().filter_map(id_at);
        let loops = self.spill_loops.into_iter();
        let spill_loops = loops.map(|places| places.into_iter().filter_map(id_at).collect());
        store
            .circular
            .restore(ids, spill_loops.collect(), self.circular_revision);

        store.random = RandomSource::from_state(self.random_state);
        store.objects.moved_merges = self.moved_merges;
        store.spill_holder_changes = self.spill_holder_changes;
        store.styles.truncate(self.style_count);
    }
}

#[cfg(test)]
mod tests;
