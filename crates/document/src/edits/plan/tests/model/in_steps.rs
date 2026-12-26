//! The model while a list of edits is made: it can go back to what it was.

use std::borrow::Cow;

use sheetwrite_base::{Area, CellPos, Lines};

use super::Model;
use crate::cell_block::CellBlock;
use crate::change::{ChangeRefusal, NoRoom};
use crate::document::RowsToRemove;
use crate::edits::allowed_change::AllowedChange;
use crate::edits::apply::Permissions;
use crate::edits::cell_input::CellInput;
use crate::edits::copied_parts::{CopiedStyles, CopyOperation};
use crate::edits::edit::FillRule;
use crate::edits::workbook::{
    CalculatedCells, CopiedCells, EditableWorkbook, EditedSheet, EditedWorkbook, FinishedEdit,
    Follows, LockState, NoOrder, NoTyping, Operands, ProtectedWorkbook, RuleAnswer, RuleValue,
    TriedCell, TypedCells, UndoList,
};
use crate::formula::{Formula, FormulaReferences};
use crate::frozen_panes::FrozenPanes;
use crate::ids::{ObjectId, SheetId};
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::sheet_protection::SheetProtection;
use crate::sheet_settings::SettingsChange;
use crate::sort_keys::SortKeys;
use crate::sorted_rows::RowOrder;
use crate::style::{Font, Style};
use crate::style_runs::StyleRuns;
use crate::table::Table;
use crate::tabs::Tabs;

/// The model while a list of edits is made.
pub(in crate::edits::plan::tests) struct ModelInSteps<'m> {
    pub(super) before: Model,
    pub(super) model: &'m mut Model,
}

impl ProtectedWorkbook for ModelInSteps<'_> {
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange> {
        self.model.protected_ranges(sheet_id, areas)
    }

    fn locks_sheets(&self) -> bool {
        self.model.locks_sheets()
    }

    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection> {
        self.model.sheet_protection(sheet_id)
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        self.model.locked_by_format(area)
    }

    fn permissions(&self) -> &Permissions {
        self.model.permissions()
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        self.model.formula_references()
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        self.model.names_all_it_reads(formula)
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        self.model.is_same_across_row(formula)
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        self.model.lock_states(sheet_id, lock, written_at, area)
    }
}

impl EditedWorkbook for ModelInSteps<'_> {
    fn local_revision(&self) -> u32 {
        self.model.local_revision()
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        self.model.sheet(typed_name)
    }

    fn tabs(&self) -> Tabs {
        self.model.tabs()
    }

    fn new_sheet_id(&self) -> SheetId {
        self.model.new_sheet_id()
    }

    fn frozen_panes(&self, _sheet_id: &SheetId) -> FrozenPanes {
        FrozenPanes::default()
    }

    fn plain_font(&self) -> Font {
        Font::default()
    }

    fn has_settings(&self, _sheet_id: &SheetId, _change: &SettingsChange) -> bool {
        false
    }

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject> {
        self.model.object(key)
    }

    fn new_object_id(&self) -> ObjectId {
        self.model.new_object_id()
    }

    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<DocumentObject> {
        self.model.objects_on(sheet_id, object_type, areas)
    }

    fn tables(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<Table> {
        self.model.tables(sheet_id, areas)
    }

    fn rows_to_remove(&self, sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        self.model.rows_to_remove(sheet_id, rows)
    }

    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        self.model.rule_values(sheet_id, formula, written_at, cells)
    }

    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        self.model.list_answers(sheet_id, source, written_at, cells)
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        self.model.fixed_cells(sheet_id, areas, is_clear)
    }

    fn spills(&self, cells: &SheetArea) -> Vec<Area> {
        self.model.spills(cells)
    }

    fn pivots(&self, sheet_id: &SheetId) -> Vec<Area> {
        self.model.pivots(sheet_id)
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        self.model.cells_not_loaded(area)
    }

    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        self.model.typed_cells(cells, text)
    }

    fn styles_after(&self, cells: &SheetArea, change: Option<&Style>) -> Option<StyleRuns> {
        self.model.styles_after(cells, change)
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        self.model.holds(area, block)
    }

    fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        self.model.first_content(area)
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.model.has_nothing(area)
    }

    fn has_object(&self, cells: &SheetArea, object_type: ObjectType) -> bool {
        self.model.has_object(cells, object_type)
    }

    fn add_styles(&self, styles: &[Option<Style>]) -> Option<Vec<u32>> {
        self.model.add_styles(styles)
    }

    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        self.model.sorted_rows(rows, keys)
    }

    fn merges(&self, cells: &SheetArea) -> Vec<Area> {
        self.model.merges(cells)
    }

    fn copied_cells(&self, cells: &SheetArea, is_values: bool) -> Option<CopiedCells> {
        self.model.copied_cells(cells, is_values)
    }

    fn content_of(&self, cells: &SheetArea) -> Option<CellBlock> {
        self.model.content_of(cells)
    }

    fn calculated(
        &self,
        operation: CopyOperation,
        operands: &[Operands<'_>],
    ) -> Vec<Option<CellInput<'static>>> {
        self.model.calculated(operation, operands)
    }

    fn styles_when_emptied(&self, cells: &SheetArea) -> Vec<Option<u32>> {
        self.model.styles_when_emptied(cells)
    }

    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Option<Vec<Option<CellInput<'static>>>> {
        self.model.series_after(source, copied, target, rule)
    }

    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Option<StyleRuns> {
        self.model
            .styles_after_paste(sheet_id, pasted, parts, keeps_locks)
    }

    fn formula_at<'t>(
        &self,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
        follows: Follows,
    ) -> Result<Cow<'t, str>, String> {
        self.model.formula_at(text, written_at, at, follows)
    }

    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        self.model.check_changes(changes)
    }
}

impl EditableWorkbook for ModelInSteps<'_> {
    fn make(&mut self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        if !self.model.has_memory {
            return Err(ChangeRefusal::NoRoom(NoRoom::Memory));
        }

        for change in changes.iter().map(AllowedChange::change) {
            for (place, _) in self.model.contents(change) {
                self.model.unsaved.insert(place);
            }
            self.model.make(change);
        }
        Ok(())
    }

    fn finish(self, undo_list: UndoList) -> Result<FinishedEdit, ChangeRefusal> {
        if let Err(refusal) = self.model.check_changes(Vec::new()) {
            self.take_back();
            return Err(refusal);
        }

        if undo_list == UndoList::Added {
            self.model.undo.push(self.before.cells);
        }
        // Each list of a test has all the room.
        self.model.unsaved.clear();
        self.model.revision += 1;
        Ok(FinishedEdit {
            local_revision: self.model.revision,
            changed_objects: ObjectChanges::default(),
        })
    }

    fn take_back(self) {
        *self.model = self.before;
    }
}
