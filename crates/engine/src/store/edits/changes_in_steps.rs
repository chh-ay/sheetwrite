//! One edit that is made in steps, because a later part depends on what the earlier
//! ones did, and that can be taken back until it is finished.

use sheetwrite_document::{Change, ChangeRefusal, Undo};

use super::made_changes::MadeChanges;
use super::room::UnsavedLimit;
use crate::eval::RandomSource;
use crate::graph::DirtyState;
use crate::spill::SpillState;
use crate::store::pivots::shown::ShownPivot;
use crate::store::CellStore;
use crate::types::AbsCellKey;

/// Makes one edit out of several lists of changes: one revision, one undo, one
/// report. Dropping it takes everything back, so an error between two steps leaves no
/// half of an edit.
#[must_use = "dropping it takes the changes back"]
pub struct ChangesInSteps<'s> {
    store: &'s mut CellStore,
    revision: u64,
    /// What undoes each step, the first step first.
    undo_of_steps: Vec<Vec<Change>>,
    /// `None` once the edit is finished.
    before: Option<BeforeSteps>,
}

/// What the changes back don't restore. The cells note their results themselves.
struct BeforeSteps {
    sheets: Vec<SheetBefore>,
    circular: Vec<AbsCellKey>,
    circular_revision: u32,
    pivots: Vec<ShownPivot>,
    volatile_serial: f64,
    random_state: u64,
    spill_holder_changes: Vec<u32>,
}

struct SheetBefore {
    spill: SpillState,
    /// Cells that waited for a calculation already.
    waiting: DirtyState,
}

impl CellStore {
    /// Begins an edit whose parts are made with [`ChangesInSteps::make`].
    pub fn changes_in_steps(&mut self) -> ChangesInSteps<'_> {
        let before = BeforeSteps::of(self);
        self.keep_unsaved_cells();
        for sheet in &mut self.sheets {
            sheet.cells.note_replaced_results();
        }

        // Its writes pass the limit of unsaved cells, which is asked at the end.
        let revision = self.begin_history_step();
        ChangesInSteps {
            store: self,
            revision,
            undo_of_steps: Vec::new(),
            before: Some(before),
        }
    }
}

impl std::fmt::Debug for ChangesInSteps<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChangesInSteps")
            .field("revision", &self.revision)
            .field("undo_of_steps", &self.undo_of_steps)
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
    pub fn make(&mut self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let checked = self.store.checked(changes, UnsavedLimit::OfWholeEdit)?;
        let undo = self.store.changes_back(&checked)?;

        self.store.note_results_of(&checked);
        self.store.write_checked(&checked, self.revision)?;
        self.undo_of_steps.push(undo);
        Ok(())
    }

    /// The store with the steps so far. Results can be out of date.
    #[must_use]
    pub const fn store(&self) -> &CellStore {
        self.store
    }

    /// The store with the results of the steps so far. For questions that try a value
    /// in a cell and put the old one back.
    pub fn calculated_store(&mut self) -> &mut CellStore {
        self.store.recompute_changed();
        self.store
    }

    /// Whether the edit could be finished as it is now.
    ///
    /// # Errors
    ///
    /// When it leaves more unsaved cells than a sheet may have.
    pub fn check_limits(&self) -> Result<(), ChangeRefusal> {
        self.store
            .check_unsaved_limit()
            .map_err(ChangeRefusal::NoRoom)
    }

    /// Calculates what the steps changed and keeps it.
    ///
    /// # Errors
    ///
    /// Those of [`Self::check_limits`]. The steps are taken back then.
    pub fn finish(mut self) -> Result<MadeChanges, ChangeRefusal> {
        self.check_limits()?;
        self.before = None;
        self.store.stop_noting();
        self.store.commit_sources();

        let steps = std::mem::take(&mut self.undo_of_steps);
        Ok(MadeChanges {
            undo: Undo::new(steps.into_iter().rev().flatten().collect()),
            revision: self.revision,
        })
    }

    /// Leaves the store as it was before the first step, results included. Nothing is
    /// calculated or reported.
    pub fn take_back(self) {
        // Dropping it does that.
    }
}

impl Drop for ChangesInSteps<'_> {
    fn drop(&mut self) {
        let Some(before) = self.before.take() else {
            return;
        };

        for undo in self.undo_of_steps.drain(..).rev() {
            self.store.write_back(&undo);
        }
        for sheet in &mut self.store.sheets {
            sheet.cells.restore_replaced_results();
        }
        before.restore(self.store);
        self.store.restore_unsaved_cells();
        self.store.drop_mutation(self.revision);
    }
}

impl BeforeSteps {
    fn of(store: &CellStore) -> Self {
        let circular = store.circular.formulas().ids();

        Self {
            sheets: store
                .sheets
                .iter()
                .map(|sheet| SheetBefore {
                    spill: sheet.spill.clone(),
                    waiting: sheet.formulas.dirty().clone(),
                })
                .collect(),
            circular: circular
                .filter_map(|id| store.formula_slots.location(id))
                .collect(),
            circular_revision: store.circular.revision(),
            pivots: store
                .pivots
                .as_deref()
                .map_or_else(Vec::new, |registry| registry.shown()),
            volatile_serial: store.volatile_serial,
            random_state: store.random.state(),
            spill_holder_changes: store.spill_holder_changes.clone(),
        }
    }

    fn restore(self, store: &mut CellStore) {
        for (sheet, before) in store.sheets.iter_mut().zip(self.sheets) {
            sheet.spill = before.spill;
            sheet.formulas.set_dirty(before.waiting);
        }

        // A formula that was put back has a new id.
        let sheets = &store.sheets;
        let places = self.circular.into_iter();
        let ids = places.filter_map(|key| sheets[key.sheet].formulas.id(key.local()));
        store.circular.restore(ids, self.circular_revision);

        if let Some(registry) = store.pivots.as_deref_mut() {
            registry.restore(self.pivots);
        }
        store.volatile_serial = self.volatile_serial;
        store.random = RandomSource::from_state(self.random_state);
        store.spill_holder_changes = self.spill_holder_changes;
    }
}

#[cfg(test)]
mod tests;
