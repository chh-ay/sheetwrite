//! Notes, links, merges and the other objects of the workbook. The document
//! holds them; the engine tells it when cells move, before it moves them.

mod merges_in_spills;

use super::lost_formulas::CellBefore;
use super::object_formulas::ObjectFormulas;
use super::tables::{tables_among, WithoutTable};
use super::*;
use crate::families::{is_loaded, request, Module};
use crate::formula_rewrite::{remove_formula_sheet, rename_formula_sheet, shift_from};
use crate::formula_slots::FormulaBits;
use crate::store::names::{marked, without_marks};
use crate::store::new_names::{write_cells_of_tables, write_lost_names, write_new_names};
use crate::tables::TableEdit;
use sheetwrite_base::{CellPos, Cut, LineMove, LineShift, PartShift, Shift};
use sheetwrite_document::{
    change_answer, document_as_changes, from_json, from_json_with, move_answer, objects_answer,
    refusal_answer, shifted_areas, to_json, ChangeError, Document, DocumentChanges, DocumentObject,
    DocumentRefusal, FrozenColumnCount, FrozenPanes, FrozenRowCount, MadeBy, MovedCells,
    MovedObjects, ObjectChanges, ObjectKey, ObjectRefusal, ObjectScope, ObjectType, OnDemandCode,
    Problem, RecordError, RenamedName, RowOrder, SettingsChange, SheetId, SheetKind, SheetName,
    SheetSettings, SheetVisibility, SortedRows, Tab, TabChange, WorkbookSettings,
};

/// The names of sheets and the frozen rows and columns are given from outside,
/// until the document holds the tabs and settings that people see.
#[derive(Debug, Default)]
pub(crate) struct WorkbookObjects {
    document: Document,
    side_effect: SideEffect,
    /// What an undo of the last move has to change.
    lost_settings: Vec<(SheetId, SettingsChange)>,
    /// The sheets of the last move that had settings.
    moved_settings: Vec<SheetId>,
    /// Where merges came or went since the last calculation. The spills there run
    /// again.
    pub(in crate::store) moved_merges: Vec<(SheetId, DirtyRect)>,
    /// New tables whose header cells no load has brought yet.
    pub(in crate::store) unchecked_tables: Vec<ObjectKey>,
}

/// What undoes a change of the document.
pub(crate) struct DocumentUndo {
    pub(crate) changes: DocumentChanges,
    /// The formulas that these don't restore.
    pub(crate) lost_formulas: Vec<CellBefore>,
}

pub(crate) fn on_demand_code() -> OnDemandCode {
    if is_loaded(Module::Objects) {
        OnDemandCode::Loaded
    } else {
        OnDemandCode::NotLoaded
    }
}

/// Has the loader fetch the code that a refused text needs.
fn request_missing_code(error: &RecordError) {
    if *error == RecordError::NotLoaded {
        request(Module::Objects);
    }
}

const fn spill_holder_cell(object: &DocumentObject) -> Option<CellKey> {
    if let DocumentObject::SpillHolder(holder) = object {
        Some((holder.cell.row.index(), holder.cell.col.index()))
    } else {
        None
    }
}

/// What an edit or a load did to the objects without being asked: they moved with their
/// cells, followed a sheet, or were corrected.
#[derive(Debug, Default)]
enum SideEffect {
    #[default]
    Untouched,
    Changed(MovedObjects),
    Refused(ChangeError),
}

/// The status of an edit that an object refuses, such as a cut through a merge.
/// [`CellStore::take_side_effects`] says which.
pub(crate) const REFUSED_BY_OBJECT: u32 = 5;

/// Why cells stayed where they were.
#[derive(Clone, Copy, Debug)]
pub(crate) enum NotMoved {
    /// [`CellStore::take_side_effects`] says by which object.
    Refused,
    NoRoom,
    /// The sheet doesn't have the lines.
    Invalid,
}

pub(crate) const fn status_of_move(moved: Result<(), NotMoved>) -> u32 {
    match moved {
        Ok(()) => BLOCK_OK,
        Err(NotMoved::Refused) => REFUSED_BY_OBJECT,
        Err(NotMoved::NoRoom) => BLOCK_RESOURCE_LIMIT,
        Err(NotMoved::Invalid) => BLOCK_INVALID,
    }
}

/// How cells move, without the ids of the sheets.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ObjectMove<'a> {
    /// Inserted or removed lines, which move the edge of the frozen ones along.
    Shift(Shift),
    MoveLines(LineMove),
    /// Excel's Insert and Delete of cells, with the last cell of the sheet.
    ShiftPart(PartShift, CellPos),
    /// With objects that change together with it, in the places after it: a cut over a
    /// table is only possible with the removal of that table.
    Cut(Cut, &'a ObjectChanges),
    /// The rows of the area in a new order.
    Sort(Area, &'a [u32]),
}

impl CellStore {
    pub(crate) fn has_spill_holders(&self) -> bool {
        let objects = self.objects.document.objects();
        objects.has(ObjectType::SpillHolder)
    }

    /// The formulas with a [`sheetwrite_document::SpillHolder`], and the cells that
    /// have one but no formula any more, each once.
    pub(crate) fn spill_holders(&self) -> (FormulaBits, Vec<AbsCellKey>) {
        let mut marked = FormulaBits::default();
        let mut without_formula = Vec::new();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            let Some(id) = self.tabs.id(sheet) else {
                continue;
            };
            let scope = ObjectScope::Sheet(id.clone());
            let holders = self.objects.document.objects();
            let cells = holders
                .iter(&scope, ObjectType::SpillHolder)
                .filter_map(spill_holder_cell);
            for cell in cells {
                match data.formulas.id(cell) {
                    Some(formula) => _ = marked.insert(formula),
                    None => without_formula.push(AbsCellKey::from_local(sheet, cell)),
                }
            }
        }

        // Two marks can come to lie on one cell.
        without_formula.sort_unstable();
        without_formula.dedup();
        (marked, without_formula)
    }

    /// Changes the document as a change of its tabs needs it: the formulas of objects get
    /// the new name of a sheet, and lose a removed one. What follows is up to the caller.
    pub(super) fn change_document_with_tabs(
        &mut self,
        changes: DocumentChanges,
        made_by: MadeBy,
    ) -> Result<DocumentChanges, DocumentRefusal> {
        let document = &mut self.objects.document;
        let mut renamed = Vec::new();
        let mut removed = Vec::new();
        for change in &changes.tabs {
            match change {
                TabChange::Rename { sheet_id, name } => {
                    let before = document.tabs().tab(sheet_id).map(|tab| tab.name.clone());
                    renamed.extend(before.map(|earlier| (earlier, name.clone())));
                }
                TabChange::Remove { sheet_id } => {
                    let before = document.tabs().tab(sheet_id);
                    removed.extend(before.map(|tab| tab.name.clone()));
                }
                TabChange::Add { .. }
                | TabChange::Move { .. }
                | TabChange::Show { .. }
                | TabChange::Paint { .. } => {}
            }
        }

        let mut undo = document.change_made_by(changes, made_by)?;
        let mut given_back = ObjectChanges::default();
        for (earlier, name) in &renamed {
            let rename = |_: &ObjectScope, text: &str| {
                rename_formula_sheet(text, earlier.as_str(), name.as_str())
            };
            match document.change_formulas(&rename) {
                // The earlier name undoes that by itself.
                Ok(before) => given_back = given_back.joined_with(before),
                Err(refusal) => {
                    undo.objects = undo.objects.joined_with(given_back);
                    let taken_back = document.change_made_by(undo, MadeBy::TakingBack);
                    assert!(taken_back.is_ok(), "the document was like this before");
                    return Err(DocumentRefusal::Object(refusal));
                }
            }
        }
        for name in &removed {
            let remove = |_: &ObjectScope, text: &str| remove_formula_sheet(text, name.as_str());
            // A formula that would get too long keeps the name, which means `#REF!` too.
            let before = document.change_formulas(&remove).unwrap_or_default();
            undo.objects = undo.objects.joined_with(before);
        }

        Ok(undo)
    }

    pub(super) fn read_hidden_rows_of(&mut self, sheet_id: &SheetId) {
        if let Some(sheet) = self.tabs.with_id(sheet_id) {
            self.read_hidden_rows(sheet);
        }
    }

    /// Everything that follows the document, given what undoes the change. Returns the
    /// formulas that the undo doesn't restore.
    pub(super) fn document_changed(
        &mut self,
        undo: &DocumentChanges,
        without: WithoutTable,
    ) -> Vec<CellBefore> {
        let lost = self.objects_changed(&undo.objects_before(), without);
        if !undo.workbook.is_empty() {
            self.read_calculation_settings();
        }

        let mut sheets: Vec<_> = undo
            .settings
            .iter()
            .filter(|(_, change)| matches!(change, SettingsChange::Rows(_)))
            .filter_map(|(sheet_id, _)| self.tabs.with_id(sheet_id))
            .collect();
        sheets.dedup();
        for sheet in sheets {
            self.read_hidden_rows(sheet);
        }
        lost
    }

    /// Returns the formulas that changing the objects back doesn't restore.
    fn objects_changed(&mut self, undo: &ObjectChanges, without: WithoutTable) -> Vec<CellBefore> {
        self.spill_holders_changed(undo);
        self.objects.note_merges(undo);
        let lost = self.tables_and_names_have_changed(undo, without);
        self.model_has_changed(undo);

        lost
    }

    fn tables_and_names_have_changed(
        &mut self,
        undo: &ObjectChanges,
        without: WithoutTable,
    ) -> Vec<CellBefore> {
        let renamed = RenamedName::among(self.document().objects(), undo);
        let mut types = undo.iter().map(|(key, _)| key.object_type);
        if renamed.is_empty() || !types.any(|object_type| object_type == ObjectType::Table) {
            let lost = self.tables_have_changed(undo, without);
            self.names_have_changed(undo, &renamed);
            return lost;
        }

        let marked = marked(&renamed);
        self.mark_names(&renamed, &marked);
        let mut lost = self.tables_have_changed(undo, without);
        for cell in &mut lost {
            cell.source = without_marks(&cell.source, &renamed, &marked);
        }
        self.names_have_changed(undo, &marked);
        lost
    }

    pub(crate) const fn document(&self) -> &Document {
        &self.objects.document
    }

    /// What the load that ended last has corrected.
    pub(crate) fn load_problems(&self) -> &[Problem] {
        self.objects_changed_along()
            .map_or(&[], |changed| &changed.problems)
    }

    /// `None` when no object changed or one refused.
    pub(super) const fn objects_changed_along(&self) -> Option<&MovedObjects> {
        match &self.objects.side_effect {
            SideEffect::Changed(moved) => Some(moved),
            SideEffect::Untouched | SideEffect::Refused(_) => None,
        }
    }

    /// Has the spills run again that new or removed marks can move, given what `undo`
    /// says of them.
    #[inline(never)]
    fn spill_holders_changed(&mut self, undo: &ObjectChanges) {
        for (key, before) in undo.iter() {
            let ObjectScope::Sheet(sheet_id) = &key.scope else {
                continue;
            };
            let Some(sheet) = self.tabs.with_id(sheet_id) else {
                continue;
            };
            let data = &mut self.sheets[sheet];
            let now = self.objects.document.objects().object(key);
            let ranges = [before, now]
                .into_iter()
                .flatten()
                .filter_map(spill_holder_cell)
                .filter_map(|cell| data.spill.attempt(cell));
            for range in ranges {
                data.formulas.mark_dirty_rect(range.rect());
            }
        }
    }

    /// Makes a set of changes as JSON, or none of them. Returns
    /// `{"changed":[…],"undo":[…]}` or `{"refused":{"code":…}}`, see
    /// `crates/document/src/json_answers.rs`. With the code `not-loaded`, call it
    /// again when the family `objects` is there.
    pub fn change_objects(&mut self, changes: &str) -> String {
        self.change_objects_made_by(changes, MadeBy::ThisPerson)
    }

    pub fn change_objects_made_by(&mut self, changes: &str, made_by: MadeBy) -> String {
        let changed =
            self.objects
                .document
                .change_from_json_with(changes, on_demand_code(), made_by);

        match changed {
            Ok(undo) => {
                self.document_changed(&undo, WithoutTable::ItsCells);
                if tables_among(&undo.objects).is_empty() {
                    self.settle_pivots();
                } else {
                    self.recompute_all_sheets();
                }

                change_answer(&undo)
            }
            Err(error) => {
                if let ChangeError::Unreadable(unreadable) = &error {
                    request_missing_code(unreadable);
                }

                refusal_answer(&error)
            }
        }
    }

    /// Marks the holders of spills on a sheet that is opened, see [`Document::open_spill_holders`].
    /// A sheet that has some already keeps just those.
    pub(crate) fn open_spill_holders(&mut self, sheet: SheetHandle, cells: &[CellKey]) -> bool {
        let Some(sheet_id) = self.tabs.id(sheet) else {
            return false;
        };

        let document = &mut self.objects.document;
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let objects = document.objects();
        let has_marks = objects
            .iter(&scope, ObjectType::SpillHolder)
            .next()
            .is_some();

        has_marks || document.open_spill_holders(sheet_id, cells)
    }

    /// The objects of one type on a sheet as a JSON list; `None` for a type or a
    /// sheet that doesn't exist.
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        let sheet_id = self.tabs.id(SheetHandle::from_raw(sheet))?;
        objects_answer(&self.objects.document, Some(sheet_id), object_type)
    }

    /// Where the objects of a list are after an edit that only shifted them, four
    /// numbers each: first row and column, last row and column. `None` when they
    /// need more than that; [`Self::sheet_objects`] has everything.
    #[must_use]
    pub fn sheet_object_areas(&self, sheet: u32, object_type: &str) -> Option<Vec<u32>> {
        let sheet_id = self.tabs.id(SheetHandle::from_raw(sheet))?;
        shifted_areas(&self.objects.document, sheet_id, object_type)
    }

    /// `None` for a sheet that has no settings of its own, and for a missing one.
    #[must_use]
    pub fn sheet_settings(&self, sheet: u32) -> Option<&SheetSettings> {
        self.settings_of(self.tabs.id(SheetHandle::from_raw(sheet))?)
    }

    /// As [`Self::sheet_settings`].
    #[must_use]
    pub fn settings_of(&self, sheet_id: &SheetId) -> Option<&SheetSettings> {
        self.objects.document.settings(sheet_id)
    }

    /// What the last edit or load did to objects without being asked, in the form of
    /// [`Self::change_objects`]; `None` when it touched no object.
    pub fn take_side_effects(&mut self) -> Option<String> {
        match std::mem::take(&mut self.objects.side_effect) {
            SideEffect::Untouched => None,
            SideEffect::Changed(moved) => {
                let sheets = std::mem::take(&mut self.objects.moved_settings);
                let lost_settings = std::mem::take(&mut self.objects.lost_settings);
                let is_untouched = moved.is_empty() && sheets.is_empty();
                (!is_untouched).then(|| move_answer(&moved, &sheets, lost_settings))
            }
            SideEffect::Refused(error) => Some(refusal_answer(&error)),
        }
    }

    /// Moves cells from the first sheet to the second, or on one sheet, and the
    /// objects with them. `move_cells` runs once the objects are in their places, and
    /// returns `None` when it leaves the cells where they were. Then the objects go
    /// back, too.
    ///
    /// Formulas follow the tables last: until the cells are written, a moved formula
    /// is read with the columns where they were. A move of whole lines has to read the
    /// tables earlier, and adds what it has read to the list.
    pub(crate) fn move_with_objects<T>(
        &mut self,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
        made_by: MadeBy,
        move_cells: impl FnOnce(&mut Self, &mut Vec<TableEdit>) -> Option<T>,
    ) -> Result<T, NotMoved> {
        if !self.objects.follow(&self.tabs, sheets, cells, made_by) {
            return Err(NotMoved::Refused);
        }

        let mut moved_tables = Vec::new();
        let Some(moved) = move_cells(self, &mut moved_tables) else {
            self.take_back_objects();
            return Err(NotMoved::NoRoom);
        };

        moved_tables.extend(self.read_last_moved_tables());
        self.after_table_edits(&moved_tables, WithoutTable::Nothing);
        self.settings_follow(sheets, cells);

        Ok(moved)
    }

    fn settings_follow(&mut self, sheets: [SheetHandle; 2], cells: ObjectMove<'_>) {
        let follow = |objects: &mut WorkbookObjects, moved: &MovedCells<'_>| {
            let has_settings = |document: &Document, id: &SheetId| document.settings(id).is_some();
            let mut sheet_ids = moved.sheet_ids();
            let had_settings: Vec<_> = sheet_ids
                .iter()
                .map(|id| has_settings(&objects.document, id))
                .collect();
            let lost = objects.document.move_settings(moved);

            let mut had = had_settings.into_iter();
            sheet_ids
                .retain(|id| had.next().unwrap_or_default() || has_settings(&objects.document, id));
            objects.moved_settings = sheet_ids.into_iter().cloned().collect();
            lost
        };
        let lost = self
            .objects
            .with_moved_cells(&self.tabs, sheets, cells, follow);
        self.objects.lost_settings = lost.unwrap_or_default();

        self.read_hidden_rows(sheets[0]);
        if sheets[1] != sheets[0] {
            self.read_hidden_rows(sheets[1]);
        }
    }

    /// For a sheet of a file that is opened, before anything is calculated: nobody made an edit, and
    /// there is nothing to undo.
    pub(crate) fn load_settings(
        &mut self,
        sheet: SheetHandle,
        sheet_id: &SheetId,
        settings: SheetSettings,
    ) {
        self.objects.document.set_settings(sheet_id, settings);
        self.read_hidden_rows(sheet);
    }

    /// For a file that is opened, once its sheets are there.
    pub(crate) fn load_workbook_settings(&mut self, settings: WorkbookSettings) {
        self.objects.document.set_workbook_settings(settings);
        self.read_calculation_settings();
    }

    /// The formulas of objects follow the tables that have just changed.
    fn write_object_formulas(
        &mut self,
        undo: &mut DocumentChanges,
        made_by: MadeBy,
        without: WithoutTable,
    ) -> Result<(), DocumentRefusal> {
        let document = &mut self.objects.document;
        let functions = self.custom_functions.as_deref();
        write_new_names(document, undo, made_by, &self.tabs, functions)?;
        match without {
            WithoutTable::ItsCells => {
                write_cells_of_tables(document, undo, &self.bindings.tables, self.tabs.names())
            }
            WithoutTable::Nothing => Ok(()),
        }
    }

    /// After a move: `#REF!` for the tables and columns that it took away, where the formulas
    /// of objects name them. `before` has what moving the cells back doesn't restore. Returns
    /// what undoes it, if there was anything to write.
    pub(crate) fn write_lost_references(
        &mut self,
        before: &ObjectChanges,
        made_by: MadeBy,
    ) -> Result<Option<DocumentChanges>, DocumentRefusal> {
        let document = &mut self.objects.document;
        let patches = write_lost_names(document, before, &self.bindings.tables, made_by)?;
        if patches.is_empty() {
            return Ok(None);
        }

        let undo = DocumentChanges {
            patches,
            ..DocumentChanges::default()
        };
        self.objects_changed(&undo.objects_before(), WithoutTable::Nothing);
        Ok(Some(undo))
    }

    /// Only the document changes. What the store keeps of its objects is up to the caller.
    pub(super) fn take_document(
        &mut self,
        changes: DocumentChanges,
    ) -> Result<(), DocumentRefusal> {
        let document = &mut self.objects.document;
        document.change_made_by(changes, MadeBy::ThisPerson)?;
        Ok(())
    }

    /// Changes objects and settings together, or none of them.
    pub(crate) fn change_document(
        &mut self,
        changes: DocumentChanges,
        made_by: MadeBy,
        without: WithoutTable,
    ) -> Result<DocumentUndo, DocumentRefusal> {
        self.check_names(&changes.objects)?;
        let mut undo = self.objects.document.change_made_by(changes, made_by)?;
        if let Err(refusal) = self.write_object_formulas(&mut undo, made_by, without) {
            let document = &mut self.objects.document;
            let taken_back = document.change_made_by(undo, MadeBy::TakingBack);
            assert!(taken_back.is_ok(), "the document was like this before");
            return Err(refusal);
        }

        let lost_formulas = self.document_changed(&undo, without);
        Ok(DocumentUndo {
            changes: undo,
            lost_formulas,
        })
    }

    /// What the last move did to the objects; `None` when it changed none.
    pub(crate) fn take_moved_objects(&mut self) -> Option<MovedObjects> {
        match std::mem::take(&mut self.objects.side_effect) {
            SideEffect::Changed(moved) => Some(moved),
            SideEffect::Untouched | SideEffect::Refused(_) => None,
        }
    }

    /// The settings that moving the cells back doesn't restore after the last move.
    pub(crate) fn take_lost_settings(&mut self) -> Vec<(SheetId, SettingsChange)> {
        std::mem::take(&mut self.objects.lost_settings)
    }

    /// Why an object refused the last move, if one did.
    pub(crate) fn take_objects_refusal(&mut self) -> Option<DocumentRefusal> {
        match std::mem::take(&mut self.objects.side_effect) {
            SideEffect::Refused(ChangeError::Refused(refusal)) => Some(refusal),
            SideEffect::Refused(ChangeError::Unreadable(_))
            | SideEffect::Untouched
            | SideEffect::Changed(_) => None,
        }
    }

    /// Puts the objects back when their cells couldn't move after all.
    fn take_back_objects(&mut self) {
        if let SideEffect::Changed(moved) = std::mem::take(&mut self.objects.side_effect) {
            let tables = tables_among(&moved.previous);
            self.objects.document.take_back_objects(moved);
            self.read_changed_tables(&tables);
        }
    }
}

/// Changes that an undo step holds, after a later edit of one sheet; `None` when
/// one of them can't be read, for want of the family `objects` for example, or
/// the edit can't exist. `edit` is what
/// [`crate::formula_after_edit`] takes.
#[must_use]
pub fn object_changes_after_edit(changes: &str, sheet_id: &str, edit: &[u32]) -> Option<String> {
    let saved: DocumentChanges = from_json_with(changes, on_demand_code())
        .inspect_err(request_missing_code)
        .ok()?;
    let edited_sheet = SheetId::new(sheet_id)?;

    Some(to_json(
        &saved.after_shift(&edited_sheet, shift_from(edit)?),
    ))
}

impl CellStore {
    /// The references in a rule's formula, read the way they follow moved cells.
    pub(crate) const fn object_formulas(&self) -> ObjectFormulas<'_> {
        ObjectFormulas { tabs: &self.tabs }
    }
}

impl WorkbookObjects {
    pub(crate) const fn document(&self) -> &Document {
        &self.document
    }

    /// A load can't be undone, so [`CellStore::take_side_effects`] gives no undo.
    pub(in crate::store) fn note_load(&mut self, previous: ObjectChanges, problems: Vec<Problem>) {
        assert!(
            match &self.side_effect {
                SideEffect::Untouched | SideEffect::Refused(_) => true,
                SideEffect::Changed(changed) => changed.is_empty(),
            },
            "a load would replace what an edit did to objects and nobody has read"
        );
        self.side_effect = SideEffect::Changed(MovedObjects {
            previous,
            problems,
            ..MovedObjects::default()
        });
    }

    pub(in crate::store) fn note_refused_load(&mut self, refusal: DocumentRefusal) {
        self.side_effect = SideEffect::Refused(refusal.into());
    }

    /// Gives the sheet that had the id `earlier` this id and name. Returns `false`,
    /// changing nothing, for ones that another sheet has.
    pub(crate) fn name_sheet(
        &mut self,
        sheet_id: &SheetId,
        earlier: Option<&SheetId>,
        name: &str,
    ) -> bool {
        let sheet_name = SheetName::kept(name);

        let tabs = self.document.tabs();
        let mut changes = Vec::new();
        if tabs.tab(sheet_id).is_some() {
            changes.push(TabChange::Rename {
                sheet_id: sheet_id.clone(),
                name: sheet_name,
            });
        } else {
            let mut place = tabs.as_slice().len();
            if let Some(replaced_id) = earlier {
                place -= 1;
                changes.push(TabChange::Remove {
                    sheet_id: replaced_id.clone(),
                });
            }

            changes.push(TabChange::Add {
                place,
                tab: Tab {
                    sheet_id: sheet_id.clone(),
                    name: sheet_name,
                    visibility: SheetVisibility::Visible,
                    kind: SheetKind::Worksheet,
                    color: None,
                },
            });
        }

        self.change_tabs(changes).is_ok()
    }

    /// For the names, which the engine reads again by itself.
    pub(in crate::store) fn change_objects(
        &mut self,
        objects: ObjectChanges,
    ) -> Result<ObjectChanges, DocumentRefusal> {
        let changes = DocumentChanges {
            objects,
            ..DocumentChanges::default()
        };
        let undo = self.document.change_made_by(changes, MadeBy::ThisPerson)?;
        Ok(undo.objects)
    }

    /// Returns the changes that undo what this did to objects.
    fn change_tabs(&mut self, tabs: Vec<TabChange>) -> Result<ObjectChanges, DocumentRefusal> {
        let changes = DocumentChanges {
            tabs,
            ..DocumentChanges::default()
        };
        let undo = self.document.change_made_by(changes, MadeBy::ThisPerson)?;
        Ok(undo.objects)
    }

    /// The objects for another instance of the engine, see `store/transfer.rs`.
    pub(crate) fn as_transfer(&self) -> String {
        document_as_changes(&self.document)
    }

    /// The id of each sheet with settings, and these as [`Self::read_settings`] takes them.
    pub(crate) fn settings_as_transfer(&self) -> Vec<(&str, String)> {
        let all = self.document.settings_by_sheet();
        all.map(|(sheet_id, settings)| (sheet_id.as_str(), to_json(settings)))
            .collect()
    }

    /// Returns `false` for a text that holds none.
    pub(crate) fn read_settings(&mut self, sheet_id: &str, settings: &str) -> bool {
        let read = SheetId::new(sheet_id).zip(from_json(settings).ok());
        read.is_some_and(|(id, own)| {
            self.document.set_settings(&id, own);
            true
        })
    }

    /// Returns `false` for a text that holds none.
    pub(crate) fn read_workbook_settings(&mut self, settings: &str) -> bool {
        from_json(settings).is_ok_and(|own| {
            self.document.set_workbook_settings(own);
            true
        })
    }

    /// Reads the document's tabs and what [`Self::as_transfer`] wrote. Returns `false`
    /// for other texts.
    pub(crate) fn read_transfer(&mut self, tabs: &str, objects: &str) -> bool {
        let Ok(all) = from_json(tabs) else {
            return false;
        };

        self.document = Document::with_tabs(all);
        self.document
            .change_from_json_with(objects, on_demand_code(), MadeBy::Peer)
            .is_ok()
    }

    /// Writes the new name of a sheet in the formulas of objects. Its earlier name
    /// undoes that, so [`CellStore::take_side_effects`] gives no undo.
    pub(crate) fn rename_sheet_in_formulas(&mut self, earlier: &str, name: &str) {
        let rename = |_: &ObjectScope, text: &str| rename_formula_sheet(text, earlier, name);
        self.side_effect = match self.document.change_formulas(&rename) {
            Ok(previous) => SideEffect::Changed(MovedObjects {
                previous,
                ..MovedObjects::default()
            }),
            Err(refusal) => SideEffect::Refused(DocumentRefusal::Object(refusal).into()),
        };
    }

    /// Removes the sheet with its objects, and its cells from the formulas of others.
    /// [`CellStore::take_side_effects`] gives the undo.
    pub(crate) fn remove_sheet(&mut self, sheet_id: SheetId, name: &str) {
        self.side_effect = match self.change_tabs(vec![TabChange::Remove { sheet_id }]) {
            Ok(removed) => {
                let remove = |_: &ObjectScope, text: &str| remove_formula_sheet(text, name);
                // A formula that would get too long keeps the name, which means `#REF!` too.
                let changed = self.document.change_formulas(&remove).unwrap_or_default();
                let undo = removed.joined_with(changed);
                SideEffect::Changed(MovedObjects {
                    previous: undo.clone(),
                    not_restored_by_moving_back: undo,
                    ..MovedObjects::default()
                })
            }
            Err(refusal) => SideEffect::Refused(refusal.into()),
        };
    }

    fn merges_across_frozen_lines(
        &self,
        tabs: &Tabs,
        moved: &MovedObjects,
        sheets: [SheetHandle; 2],
    ) -> Vec<ObjectKey> {
        let crosses = |key: &ObjectKey| {
            let Some(DocumentObject::Merge(merge)) = self.document.objects().object(key) else {
                return false;
            };

            let mut sheet_ids = sheets.into_iter().filter_map(|sheet| tabs.id(sheet));
            let settings = sheet_ids
                .find(|sheet_id| key.is_on(sheet_id))
                .and_then(|sheet_id| self.document.settings(sheet_id));
            settings.is_some_and(|own| is_across(merge.area.area(), own.frozen))
        };

        let changed = moved.previous.iter().map(|(key, _)| key);
        changed.filter(|key| crosses(key)).cloned().collect()
    }

    fn follow(
        &mut self,
        tabs: &Tabs,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
        made_by: MadeBy,
    ) -> bool {
        self.side_effect = SideEffect::Untouched;
        self.lost_settings.clear();
        self.moved_settings.clear();
        let changes = match cells {
            ObjectMove::Cut(_, objects) => objects.clone(),
            ObjectMove::Shift(_)
            | ObjectMove::MoveLines(_)
            | ObjectMove::ShiftPart(..)
            | ObjectMove::Sort(..) => ObjectChanges::default(),
        };

        let formulas = ObjectFormulas { tabs };
        let followed = self.with_moved_cells(tabs, sheets, cells, |objects, by_person| {
            let moved = &by_person.made_by(made_by);
            let outcome = objects
                .document
                .move_objects(moved, changes.clone(), &formulas)?;
            // Where an undo puts a merge, it was before.
            let was_there = matches!(made_by, MadeBy::Undo | MadeBy::TakingBack);
            if was_there || matches!(cells, ObjectMove::Shift(_)) {
                return Ok(outcome);
            }

            let mut across = objects.merges_across_frozen_lines(tabs, &outcome, sheets);
            let Some(merge) = across.pop() else {
                return Ok(outcome);
            };

            objects.document.take_back_objects(outcome);
            match made_by {
                MadeBy::ThisPerson => {
                    return Err(DocumentRefusal::Object(ObjectRefusal::TearsMerge(merge)));
                }
                MadeBy::Undo | MadeBy::TakingBack | MadeBy::Peer => {}
            }

            across.push(merge);
            objects
                .document
                .move_objects(moved, changes.removing(across), &formulas)
        });

        match followed {
            // A sheet without an id has no objects.
            None => true,
            Some(Ok(outcome)) => {
                self.note_merges(&outcome.previous);
                self.note_shifted_merges(&outcome);
                self.side_effect = SideEffect::Changed(outcome);
                true
            }
            Some(Err(refusal)) => {
                self.side_effect = SideEffect::Refused(refusal.into());
                false
            }
        }
    }

    /// `None` when a sheet has no id, or for an order that isn't one of the rows.
    fn with_moved_cells<T>(
        &mut self,
        tabs: &Tabs,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
        act: impl FnOnce(&mut Self, &MovedCells<'_>) -> T,
    ) -> Option<T> {
        let source = tabs.id(sheets[0])?;
        let target = tabs.id(sheets[1])?;

        Some(match cells {
            ObjectMove::Shift(shift) => act(self, &MovedCells::on_sheet(source, shift)),
            ObjectMove::MoveLines(moved) => {
                let shift = Shift::Lines(LineShift::Move(moved));
                act(self, &MovedCells::on_sheet(source, shift))
            }
            ObjectMove::ShiftPart(part, last_cell) => {
                let moved = MovedCells::on_sheet(source, Shift::Part(part));
                act(self, &moved.ending_at(last_cell))
            }
            ObjectMove::Cut(cut, _) => act(self, &MovedCells::cut(source, target, cut)),
            ObjectMove::Sort(area, order) => {
                let rows = SortedRows::new(area, &RowOrder::from_permutation(order.to_vec())?)?;
                act(self, &MovedCells::sort(source, &rows))
            }
        })
    }
}

fn is_across(area: Area, frozen: FrozenPanes) -> bool {
    let frozen_rows = frozen.rows.map_or(0, FrozenRowCount::get);
    let frozen_columns = frozen.columns.map_or(0, FrozenColumnCount::get);
    let (first, last) = (area.first(), area.last());
    let crosses_rows = first.row.index() < frozen_rows && frozen_rows <= last.row.index();
    let crosses_columns = first.col.index() < frozen_columns && frozen_columns <= last.col.index();

    crosses_rows || crosses_columns
}
