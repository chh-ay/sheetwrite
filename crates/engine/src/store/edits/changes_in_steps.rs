//! One edit that is made in steps, because a later part depends on what the earlier
//! ones did, and that can be taken back until it is finished.

use std::iter::from_fn;

use sheetwrite_document::{
    AllowedChange, Change, ChangeRefusal, DocumentChanges, EditPart, InPlaceChange, MadeBy,
    MovePart, SentChanges, SheetId, StyleTable, Undo, UndoPart,
};

use super::carried_along::CarriedAlong;
use super::made_changes::MadeChanges;
use super::room::UnsavedLimit;
use crate::cells::StorageSize;
use crate::eval::{RandomSource, SpillHolderChange};
use crate::formula_slots::{ChangedFormulas, FormulaId};
use crate::graph::{DirtyRect, DirtyState};
use crate::store::CellStore;
use crate::types::AbsCellKey;

/// Whether the whole is a new edit of this person, whoever made its single changes: an
/// arrival puts this person's waiting edits on again, and they have their marks already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WholeEdit {
    /// When two spills want one cell, the one that held it before keeps it, and the edit
    /// gets the mark that tells the others.
    New,
    MadeBefore,
}

/// Makes one edit out of several lists of changes: one revision, one undo, one
/// report. Dropping it takes everything back, so an error between two steps leaves no
/// half of an edit.
#[must_use = "dropping it takes the changes back"]
pub(crate) struct ChangesInSteps<'s> {
    store: &'s mut CellStore,
    whole: WholeEdit,
    revision: u64,
    /// What others have to make too, as it was made here: without what a move had taken away
    /// already. `None` if nobody asks for it.
    sent: Option<Vec<Change>>,
    /// The first part first.
    made: Vec<MadePart>,
    /// `None` once the edit is finished.
    before: Option<BeforeSteps>,
}

/// What takes a part back, for the person and for the edit itself.
struct MadePart {
    undo: UndoPart,
    formulas: ChangedFormulas,
    /// For a part that moved cells.
    carried: Option<CarriedAlong>,
    /// How many changes were sent before it.
    sent_before: usize,
}

/// What takes back as much of a part as is made, in the order in which it was made.
#[derive(Default)]
struct BackSoFar {
    before: Vec<InPlaceChange>,
    moved: Option<MovePart>,
    after: Vec<InPlaceChange>,
}

impl From<BackSoFar> for EditPart {
    fn from(made: BackSoFar) -> Self {
        let back = made.before.into_iter().rev();
        match made.moved {
            None => Self::InPlace(back.collect()),
            Some(mut own) => {
                own.before = made.after.into_iter().rev().collect();
                own.after.extend(back);
                Self::Move(own)
            }
        }
    }
}

/// What the changes back don't restore. Cells, spills and pivots note their old state
/// themselves when it changes, so that an edit doesn't pay for all of them.
struct BeforeSteps {
    /// Of each sheet, the cells that waited for a calculation already. The edit
    /// calculates them, so there are never more than it has to do.
    waiting: Vec<DirtyState>,
    /// Of each sheet. A write past the end or a spill can have made it larger.
    sizes: Vec<StorageSize>,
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
    pub(crate) fn changes_in_steps(&mut self, whole: WholeEdit) -> ChangesInSteps<'_> {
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
            sent: None,
            made: Vec::new(),
            before: Some(before),
        }
    }
}

/// Changes that somebody else has made stay beside those of the same person.
pub(super) fn parts_of(allowed: Vec<AllowedChange>) -> Vec<(EditPart, MadeBy)> {
    let mut parts = Vec::new();
    let mut left = allowed.into_iter().peekable();
    while let Some(first) = left.next() {
        let made_by = first.made_by();
        let others = from_fn(|| left.next_if(|next| next.made_by() == made_by));
        let alike = std::iter::once(first).chain(others);
        let own = EditPart::of_edit(alike.map(AllowedChange::into_change));
        parts.extend(own.into_iter().map(|part| (part, made_by)));
    }
    parts
}

impl std::fmt::Debug for ChangesInSteps<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChangesInSteps")
            .field("whole", &self.whole)
            .field("revision", &self.revision)
            .field("part_count", &self.made.len())
            .finish_non_exhaustive()
    }
}

impl ChangesInSteps<'_> {
    /// Keeps the changes for [`MadeChanges::sent`]. Call it before the first step.
    pub(crate) fn keep_for_others(&mut self) {
        self.sent = Some(Vec::new());
    }

    fn send<'c>(&mut self, made: impl IntoIterator<Item = &'c InPlaceChange>) {
        if let Some(sent) = &mut self.sent {
            sent.extend(made.into_iter().cloned().map(Change::from));
        }
    }

    /// Makes all the changes, or none of them. It doesn't calculate: that happens
    /// when [`Self::calculated_store`] or [`Self::finish`] asks for it. A step may
    /// pass the limit of unsaved cells, which counts for the whole edit.
    ///
    /// # Errors
    ///
    /// Why nothing was changed. The steps before stay as they are.
    pub(crate) fn make(&mut self, allowed: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        self.make_all(parts_of(allowed))
    }

    pub(super) fn make_all(&mut self, parts: Vec<(EditPart, MadeBy)>) -> Result<(), ChangeRefusal> {
        let part_count = self.made.len();
        for (part, made_by) in parts {
            if let Err(refusal) = self.make_part(&part, made_by) {
                self.take_back_to(part_count);
                return Err(refusal);
            }
        }
        Ok(())
    }

    /// Makes the part, or nothing of it.
    ///
    /// # Errors
    ///
    /// Why nothing was changed.
    pub(crate) fn make_part(
        &mut self,
        part: &EditPart,
        made_by: MadeBy,
    ) -> Result<(), ChangeRefusal> {
        let sent_before = self.sent.as_ref().map_or(0, Vec::len);
        let carried = part.moves_cells().then(|| CarriedAlong::of(self.store));
        self.store.formula_slots.begin_saving(std::iter::empty());
        let mut back = BackSoFar::default();
        let made = self.write_part(part, made_by, &mut back);
        let formulas = self.store.formula_slots.end_saving();

        self.made.push(MadePart {
            undo: UndoPart::from(EditPart::from(back)),
            formulas,
            carried,
            sent_before,
        });
        if made.is_err() {
            self.take_back_to(self.made.len() - 1);
        }
        made
    }

    /// Adds to `back` whatever it has made, also when the rest can't be.
    fn write_part(
        &mut self,
        part: &EditPart,
        made_by: MadeBy,
        back: &mut BackSoFar,
    ) -> Result<(), ChangeRefusal> {
        match part {
            EditPart::InPlace(changes) => self.write_in_place(changes, made_by, &mut back.before),
            EditPart::Move(own) => {
                self.write_in_place(&own.before, made_by, &mut back.before)?;
                self.store.note_results_before_move(&own.moved);
                let saved = if made_by == MadeBy::Peer {
                    self.store.saved_sheets_of(&own.moved)
                } else {
                    Vec::new()
                };
                let made = self.store.make_move_of(own, made_by)?;
                self.store.mark_sheets_saved(&saved);
                back.moved = Some(made.back);
                if let Some(sent) = &mut self.sent {
                    sent.push(own.moved.clone().into());
                }
                let with_the_move = own.after.len() - made.left.len();
                self.send(&own.after[..with_the_move]);
                self.write_in_place(made.left, made_by, &mut back.after)
            }
        }
    }

    /// Cells that stand side by side are all checked before the first is written.
    fn write_in_place(
        &mut self,
        changes: &[InPlaceChange],
        made_by: MadeBy,
        back: &mut Vec<InPlaceChange>,
    ) -> Result<(), ChangeRefusal> {
        let are_cells = |change: &InPlaceChange| matches!(change, InPlaceChange::Cells(_));
        for alike in changes.chunk_by(|one, next| are_cells(one) && are_cells(next)) {
            if let [InPlaceChange::Objects(objects)] = alike {
                back.push(self.store.make_document_change(objects, made_by)?.into());
                self.send(alike);
                continue;
            }
            if let [InPlaceChange::FollowedObjects(objects)] = alike {
                back.push(self.write_followed(objects, made_by)?);
                continue;
            }

            let side_by_side: Vec<_> = alike
                .iter()
                .filter_map(|change| match change {
                    InPlaceChange::Cells(cells) => Some(cells),
                    InPlaceChange::Objects(_) | InPlaceChange::FollowedObjects(_) => None,
                })
                .collect();
            let checked = self
                .store
                .checked(&side_by_side, UnsavedLimit::OfWholeEdit)?;
            self.store.grow_for(&checked)?;
            let before = self.store.changes_back(&checked)?;
            let saved = if made_by == MadeBy::Peer {
                self.store.cells_saved_by(&checked)
            } else {
                Vec::new()
            };
            self.store.note_results_of(&checked);
            self.store.write_checked(&checked, self.revision)?;
            for (sheet, places) in saved {
                self.store.sheets[sheet].cells.mark_saved(places);
            }
            back.extend(before.into_iter().map(InPlaceChange::from));
            self.send(alike);
        }
        Ok(())
    }

    /// Leaves out the objects that the move has taken away already, and returns what was there.
    fn write_followed(
        &mut self,
        objects: &DocumentChanges,
        made_by: MadeBy,
    ) -> Result<InPlaceChange, ChangeRefusal> {
        let now = self.store.objects.document().objects();
        let left = now
            .without_gone(&objects.objects)
            .map(DocumentChanges::from);
        let changes = left.as_ref().unwrap_or(objects);
        let before = self.store.make_document_change(changes, made_by)?;
        if let Some(sent) = &mut self.sent {
            sent.push(Change::Document(changes.clone()));
        }
        Ok(InPlaceChange::FollowedObjects(before))
    }

    /// What takes the newest part back.
    pub(super) fn newest_undo(&mut self) -> Option<&mut UndoPart> {
        self.made.last_mut().map(|part| &mut part.undo)
    }

    pub(super) const fn part_count(&self) -> usize {
        self.made.len()
    }

    /// Leaves only the first `part_count` parts.
    pub(super) fn take_back_to(&mut self, part_count: usize) {
        for made in self.made.drain(part_count..).rev() {
            if let Some(sent) = &mut self.sent {
                sent.truncate(made.sent_before);
            }
            let ChangedFormulas {
                before,
                places_after,
            } = made.formulas;
            let CellStore {
                sheets,
                formula_slots,
                ..
            } = &mut *self.store;
            let ids = places_after.into_iter();
            formula_slots
                .begin_saving(ids.filter_map(|key| sheets[key.sheet].formulas.id(key.local())));

            self.store.write_part_back(&made.undo.part);
            let changed_on_the_way = self.store.formula_slots.end_saving().before;
            if let Some(carried) = made.carried {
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

    /// Styles that are added here go again when the edit is taken back.
    pub(crate) const fn styles(&mut self) -> &mut StyleTable {
        &mut self.store.styles
    }

    /// The store with the results of the steps so far. For questions that try a value
    /// in a cell and put the old one back.
    pub(crate) fn calculated_store(&mut self) -> &mut CellStore {
        match self.whole {
            WholeEdit::New => self
                .store
                .keeping_spill_holders(CellStore::recompute_changed),
            WholeEdit::MadeBefore => self.store.recompute_changed(),
        }
        self.store
    }

    fn add_marks(&mut self) -> Result<Option<Change>, ChangeRefusal> {
        if self.whole != WholeEdit::New || !self.store.knows_all_spills() {
            return Ok(None);
        }

        let Some(marks) = self.calculated_store().marks_of_own_edit()? else {
            return Ok(None);
        };
        let changes = DocumentChanges::from(marks);
        let part = EditPart::InPlace(vec![changes.clone().into()]);
        self.make_part(&part, MadeBy::ThisPerson)?;
        Ok(Some(Change::Document(changes)))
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
        let sent = self.sent.take().map(SentChanges::new).transpose()?;
        self.before = None;
        self.store.stop_noting();
        self.store.commit_sources();

        let made = std::mem::take(&mut self.made).into_iter().rev();
        Ok(MadeChanges {
            undo: Undo::new(made.map(|part| part.undo).collect()),
            added,
            sent,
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
        for (sheet, &size) in self.store.sheets.iter_mut().zip(&before.sizes) {
            // A sheet that stays in pages shows the same.
            _ = sheet.cells.shrink_back(size);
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
            waiting: sheets
                .clone()
                .map(|sheet| sheet.formulas.dirty().clone())
                .collect(),
            sizes: sheets.map(|sheet| sheet.cells.storage_size()).collect(),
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
