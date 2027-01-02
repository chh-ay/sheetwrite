//! One edit that is made in steps, because a later part depends on what the earlier
//! ones did, and that can be taken back until it is finished.

use std::collections::BTreeSet;
use std::iter::from_fn;

use sheetwrite_document::{
    AllowedChange, CellChange, Change, ChangeRefusal, DocumentChanges, EditPart, InPlaceChange,
    MadeBy, MoveChange, MovePart, NewIds, ObjectChanges, ObjectKey, ObjectPatch, SheetId,
    StyleTable, Undo, UndoPart,
};

use super::carried_along::CarriedAlong;
use super::cell_writing::{MarksBefore, Origin};
use super::header_names::{NamedHeaders, NamedLater};
use super::made_changes::MadeChanges;
use super::room::UnsavedLimit;
use crate::cells::StorageSize;
use crate::eval::{RandomSource, SpillHolderChange};
use crate::formula_slots::{ChangedFormulas, FormulaId};
use crate::graph::{DirtyRect, DirtyState};
use crate::store::circular::SpillLoop;
use crate::store::tables::WithoutTable;
use crate::store::CellStore;
use crate::types::{AbsCellKey, CellRange};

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
    /// The first part first.
    made: Vec<MadePart>,
    /// Of the part that is being made.
    marks: MarksBefore,
    /// `None` once the edit is finished.
    before: Option<BeforeSteps>,
}

/// What takes a part back, for the person and for the edit itself.
struct MadePart {
    undo: UndoPart,
    /// For the edit itself, if a written header cell gave a column its name. The undo of a
    /// person works the old name out from the cell, because somebody can have taken it since.
    with_names: Option<EditPart>,
    formulas: ChangedFormulas,
    /// For a part that moved cells, or took a sheet out with its names.
    carried: Option<CarriedAlong>,
    marks: MarksBefore,
}

/// The cells of a loop, and the areas that its spills want.
type LoopPlaces = (Vec<AbsCellKey>, Option<Vec<CellRange>>);

/// What takes back as much of a part as is made, in the order in which it was made.
#[derive(Clone, Default)]
struct BackSoFar {
    before: Vec<BackStep>,
    moved: Option<MovePart>,
    after: Vec<BackStep>,
}

#[derive(Clone)]
enum BackStep {
    OfUndo(InPlaceChange),
    /// The names that table columns had.
    Names(InPlaceChange),
}

impl BackSoFar {
    fn has_names(&self) -> bool {
        let mut steps = self.before.iter().chain(&self.after);
        steps.any(|step| matches!(step, BackStep::Names(_)))
    }

    fn into_part(self, with_names: bool) -> EditPart {
        let back = |made: Vec<BackStep>| {
            let steps = made.into_iter().rev();
            steps.filter_map(move |step| match step {
                BackStep::OfUndo(change) => Some(change),
                BackStep::Names(change) => with_names.then_some(change),
            })
        };
        match self.moved {
            None => EditPart::InPlace(back(self.before).collect()),
            Some(mut own) => {
                own.before = back(self.after).collect();
                own.after.extend(back(self.before));
                EditPart::Move(own)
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
    spill_loops: Vec<LoopPlaces>,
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
            made: Vec::new(),
            marks: MarksBefore::default(),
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
        let carried =
            (part.moves_cells() || part.changes_tabs()).then(|| CarriedAlong::of(self.store));
        if part.moves_cells() {
            self.store.note_all_marks(&mut self.marks);
        }
        self.make_noted(carried, |steps, back| steps.write_part(part, made_by, back))
    }

    /// Of the tables that the steps so far changed.
    ///
    /// # Errors
    ///
    /// Why no column got another name.
    pub(super) fn name_columns_by_headers(&mut self) -> Result<(), ChangeRefusal> {
        let named = self.store.headers_of_tables(&self.changed_objects())?;
        if named.is_empty() {
            return Ok(());
        }

        self.make_noted(None, |steps, back| {
            steps.write_with_names(&[], named, MadeBy::Undo, &mut back.before)
        })
    }

    /// `write` adds to what it gets whatever it has made, also when the rest can't be.
    fn make_noted(
        &mut self,
        carried: Option<CarriedAlong>,
        write: impl FnOnce(&mut Self, &mut BackSoFar) -> Result<(), ChangeRefusal>,
    ) -> Result<(), ChangeRefusal> {
        self.store.formula_slots.begin_saving(std::iter::empty());
        let mut back = BackSoFar::default();
        let made = write(self, &mut back);
        let formulas = self.store.formula_slots.end_saving();

        let with_names = back.has_names().then(|| back.clone().into_part(true));
        self.made.push(MadePart {
            undo: UndoPart::from(back.into_part(false)),
            with_names,
            formulas,
            carried,
            marks: std::mem::take(&mut self.marks),
        });
        if made.is_err() {
            self.take_back_to(self.made.len() - 1);
        }
        made
    }

    fn write_part(
        &mut self,
        part: &EditPart,
        made_by: MadeBy,
        back: &mut BackSoFar,
    ) -> Result<(), ChangeRefusal> {
        match part {
            EditPart::InPlace(changes) => {
                let without = WithoutTable::ItsCells;
                self.write_in_place(changes, None, made_by, without, &mut back.before)
            }
            EditPart::Move(own) => {
                self.write_in_place(
                    &own.before,
                    Some(&own.moved),
                    made_by,
                    WithoutTable::Nothing,
                    &mut back.before,
                )?;
                let document = self.store.document();
                own.moved
                    .check_sheets(document)
                    .map_err(ChangeRefusal::Document)?;
                self.store.note_results_before_move(&own.moved);
                let saved = if made_by == MadeBy::Peer {
                    self.store.saved_sheets_of(&own.moved)
                } else {
                    Vec::new()
                };
                let made = self.store.make_move_of(own, made_by)?;
                self.store.mark_sheets_saved(&saved);
                back.moved = Some(made.back);
                let left_to_do = back.moved.iter().flat_map(|own| &own.after);
                for objects in left_to_do.filter_map(InPlaceChange::as_objects) {
                    let before = objects.objects_before();
                    let lost = self.store.write_lost_references(&before, made_by);
                    let undo = lost.map_err(ChangeRefusal::Document)?;
                    let step = undo.map(InPlaceChange::FollowedObjects);
                    back.after.extend(step.map(BackStep::OfUndo));
                }
                let named = self.store.headers_after_move(&own.moved)?;
                self.write_with_names(&[], named, made_by, &mut back.after)?;
                let without = WithoutTable::Nothing;
                self.write_in_place(&made.left, None, made_by, without, &mut back.after)
            }
        }
    }

    /// Cells that stand side by side are all checked before the first is written. `next` is the
    /// move that comes behind them.
    fn write_in_place(
        &mut self,
        changes: &[InPlaceChange],
        next: Option<&MoveChange>,
        made_by: MadeBy,
        without: WithoutTable,
        back: &mut Vec<BackStep>,
    ) -> Result<(), ChangeRefusal> {
        let are_cells = |change: &InPlaceChange| matches!(change, InPlaceChange::Cells(_));
        let mut later = changes;
        for alike in changes.chunk_by(|one, next| are_cells(one) && are_cells(next)) {
            later = &later[alike.len()..];
            let document = self.store.document();
            alike
                .iter()
                .try_for_each(|change| change.check_sheets(document))
                .map_err(ChangeRefusal::Document)?;
            if let [InPlaceChange::Objects(objects)] = alike {
                let undo = self.store.make_document_change(objects, made_by, without)?;
                back.extend(undo.into_iter().rev().map(BackStep::OfUndo));
                continue;
            }
            if let [InPlaceChange::FollowedObjects(objects)] = alike {
                // The move can have taken some of them away already.
                let now = self.store.objects.document().objects();
                let left = now
                    .without_gone(&objects.objects)
                    .map(|own| DocumentChanges {
                        objects: own,
                        ..objects.clone()
                    });
                let changes = left.as_ref().unwrap_or(objects);
                let undo = self.store.make_document_change(changes, made_by, without)?;
                let followed = undo.into_iter().rev().map(|change| match change {
                    InPlaceChange::Objects(before) => InPlaceChange::FollowedObjects(before),
                    other @ (InPlaceChange::Cells(_) | InPlaceChange::FollowedObjects(_)) => other,
                });
                back.extend(followed.map(BackStep::OfUndo));
                continue;
            }

            let side_by_side: Vec<_> = alike
                .iter()
                .filter_map(|change| match change {
                    InPlaceChange::Cells(cells) => Some(cells),
                    InPlaceChange::Objects(_) | InPlaceChange::FollowedObjects(_) => None,
                })
                .collect();
            let objects_later = later.iter().filter_map(InPlaceChange::as_objects);
            let given_later: Vec<_> = objects_later
                .flat_map(|own| {
                    let whole = own.objects.iter().map(|(key, _)| key.clone());
                    whole.chain(own.patches.iter().map(ObjectPatch::key))
                })
                .collect();
            let later_names = NamedLater {
                tables: &given_later,
                next,
            };
            let named = self
                .store
                .headers_named_by(side_by_side.iter().copied(), later_names)?;
            self.write_with_names(&side_by_side, named, made_by, back)?;
        }
        Ok(())
    }

    fn write_with_names(
        &mut self,
        changes: &[&CellChange],
        NamedHeaders { tables, cells }: NamedHeaders,
        made_by: MadeBy,
        back: &mut Vec<BackStep>,
    ) -> Result<(), ChangeRefusal> {
        let all: Vec<_> = changes.iter().copied().chain(&cells).collect();
        let origin = match made_by {
            MadeBy::ThisPerson | MadeBy::Undo => Origin::Own,
            MadeBy::TakingBack => Origin::Back,
            MadeBy::Peer => Origin::Others,
        };
        let checked = self
            .store
            .checked(&all, UnsavedLimit::OfWholeEdit, origin)?;
        self.store.grow_for(&checked)?;
        let before = self.store.changes_back(&checked)?;
        self.store.note_marks(&checked, &mut self.marks);

        // Before the cells: a formula beside a new header means the new name.
        if let Some(renamed) = ObjectChanges::new(tables).filter(|list| !list.is_empty()) {
            let undo = self
                .store
                .change_document(renamed.into(), made_by, WithoutTable::ItsCells);
            // Formulas follow a new name there and back.
            let names = undo.map_err(ChangeRefusal::Document)?.changes;
            back.push(BackStep::Names(names.into()));
        }
        self.store.write_checked(checked, origin, self.revision)?;
        let of_cells = before.into_iter().map(InPlaceChange::from);
        back.extend(of_cells.map(BackStep::OfUndo));
        Ok(())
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

            let way_back = made.with_names.as_ref().unwrap_or(&made.undo.part);
            self.store.write_part_back(way_back);
            let changed_on_the_way = self.store.formula_slots.end_saving().before;
            if let Some(carried) = made.carried {
                carried.restore(self.store);
            }

            // In place of what the way back made of them.
            self.store.restore_formulas(changed_on_the_way);
            self.store.restore_formulas(before);
            self.store.restore_kept_sheets();
            self.store.restore_marks(made.marks);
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
            WholeEdit::New(_) => self
                .store
                .keeping_spill_holders(CellStore::recompute_changed),
            WholeEdit::MadeBefore => self.store.recompute_changed(),
        }
        self.store
    }

    fn add_marks(&mut self) -> Result<Option<Change>, ChangeRefusal> {
        let WholeEdit::New(new_ids) = self.whole else {
            return Ok(None);
        };
        if !self.store.knows_all_spills() {
            return Ok(None);
        }

        let Some(marks) = self.calculated_store().marks_of_own_edit(new_ids)? else {
            return Ok(None);
        };
        let changes = DocumentChanges::from(marks);
        let part = EditPart::InPlace(vec![changes.clone().into()]);
        self.make_part(&part, MadeBy::ThisPerson)?;
        Ok(Some(Change::Document(changes)))
    }

    /// The objects that the edit changed. Those that only followed moved cells aren't all
    /// among them.
    fn changed_objects(&self) -> BTreeSet<ObjectKey> {
        let parts = self.made.iter();
        let ways_back = parts.map(|own| own.with_names.as_ref().unwrap_or(&own.undo.part));
        ways_back.flat_map(EditPart::changed_objects).collect()
    }

    /// The sheets whose settings the edit changed or moved, without those that are gone.
    fn changed_settings(&self) -> Vec<SheetId> {
        let document = self.store.document();
        let has_settings = |sheet_id: &&SheetId| document.settings(sheet_id).is_some();
        let mut sheets = BTreeSet::new();
        for made in &self.made {
            let way_back = &made.undo.part;
            sheets.extend(way_back.sheets_with_new_settings().cloned());
            // The edit has added those.
            sheets.extend(way_back.removed_sheets().filter(has_settings).cloned());
            if let EditPart::Move(own) = way_back {
                let moved = self.store.sheets_of_move(&own.moved).into_iter();
                let ids = moved.filter_map(|sheet| self.store.tabs.id(sheet));
                sheets.extend(ids.filter(has_settings).cloned());
            }
        }
        sheets.retain(|sheet_id| document.tabs().tab(sheet_id).is_some());
        sheets.into_iter().collect()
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
        self.store.tabs.forget_kept_sheets();
        self.store.commit_sources();

        let objects = self.store.document().objects();
        let changed_objects = objects.as_changes(self.changed_objects());
        let changed_settings = self.changed_settings();
        let made = std::mem::take(&mut self.made).into_iter().rev();
        Ok(MadeChanges {
            undo: Undo::new(made.map(|part| part.undo).collect()),
            added,
            changed_objects,
            changed_settings,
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
        self.store.forget_added_sheets(before.sizes.len());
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
                .map(|known| (places(&known.formulas), known.wanted.clone()))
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
        let spill_loops = loops.map(|(places, wanted)| SpillLoop {
            formulas: places.into_iter().filter_map(id_at).collect(),
            wanted,
        });
        store
            .circular
            .restore(ids, spill_loops, self.circular_revision);

        store.random = RandomSource::from_state(self.random_state);
        store.objects.moved_merges = self.moved_merges;
        store.spill_holder_changes = self.spill_holder_changes;
        store.styles.truncate(self.style_count);
    }
}

#[cfg(test)]
mod tests;
