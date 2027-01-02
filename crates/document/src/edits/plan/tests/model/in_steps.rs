//! The model while a list of edits is made.

use std::borrow::Cow;

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines};

use super::Model;
use crate::cell_block::builder::BlockError;
use crate::cell_block::CellBlock;
use crate::change::{ChangeRefusal, NoRoom};
use crate::column_id::ColumnName;
use crate::document::RowsToRemove;
use crate::edits::apply::Permissions;
use crate::edits::cell_input::UnreadTexts;
use crate::edits::copied_parts::CopiedStyles;
use crate::edits::edit::FillRule;
use crate::edits::locks::allowed_change::AllowedChange;
use crate::edits::locks::opened_cells::Compared;
use crate::edits::workbook::{
    BroughtStyles, CalculatedCells, CopiedCells, EditableWorkbook, EditedSheet, EditedWorkbook,
    FinishedEdit, LockState, NoCells, NoOrder, NoTyping, ProtectedWorkbook, ReadTexts, RuleAnswer,
    RuleValue, SeriesCells, TriedCell, TypedCells, UndoList,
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
use crate::version::Version;
use crate::workbook_settings::CalculationSettings;

/// The model while a list of edits is made.
pub(in crate::edits::plan) struct ModelInSteps<'m> {
    pub(super) before: Model,
    pub(super) model: &'m mut Model,
}

impl ProtectedWorkbook for ModelInSteps<'_> {
    fn closes_cells(&self) -> bool {
        self.model.closes_cells()
    }

    fn locks_sheets(&self) -> bool {
        self.model.locks_sheets()
    }

    fn sheets_with_locks(&self) -> Vec<EditedSheet> {
        self.model.sheets_with_locks()
    }
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange> {
        self.model.protected_ranges(sheet_id, areas)
    }

    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection> {
        self.model.sheet_protection(sheet_id)
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        self.model.locked_by_format(area)
    }

    fn has_calculated_cells(&self, areas: &[SheetArea]) -> bool {
        self.model.has_calculated_cells(areas)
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

    fn first_blank_line(&self, axis: Axis) -> u32 {
        self.model.first_blank_line(axis)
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
    fn version(&self) -> Version {
        self.model.version
    }

    fn sheet(&self, typed_name: &str) -> Result<EditedSheet, NoCells> {
        self.model.sheet(typed_name)
    }

    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet> {
        self.model.sheet_with_id(sheet_id)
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

    fn calculation(&self) -> CalculationSettings {
        self.model.calculation()
    }

    fn plain_font(&self) -> Font {
        Font::default()
    }

    fn column_name(&self, _sheet_id: &SheetId, _column: Col) -> Option<ColumnName> {
        None
    }

    fn has_settings(&self, _sheet_id: &SheetId, _change: &SettingsChange) -> bool {
        false
    }

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject> {
        self.model.object(key)
    }

    fn table_with_id(&self, table_id: &ObjectId) -> Option<(EditedSheet, Table)> {
        self.model.table_with_id(table_id)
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

    fn table_named(&self, name: &str) -> Option<(EditedSheet, Table)> {
        self.model.table_named(name)
    }

    fn is_table_name_taken(&self, name: &str) -> bool {
        self.model.is_table_name_taken(name)
    }

    fn shows_only_numbers(&self, cells: &SheetArea) -> Result<bool, BlockError> {
        self.model.shows_only_numbers(cells)
    }

    fn header_texts(&self, cells: &SheetArea) -> Result<Vec<String>, BlockError> {
        self.model.header_texts(cells)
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

    fn read_texts(
        &self,
        cells: &SheetArea,
        texts: &UnreadTexts,
        brought: Option<BroughtStyles<'_>>,
    ) -> Result<ReadTexts, NoTyping> {
        self.model.read_texts(cells, texts, brought)
    }

    fn styles_after(
        &self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal> {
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

    fn add_styles(&self, styles: &[Style]) -> Result<Vec<u32>, ChangeRefusal> {
        self.model.add_styles(styles)
    }

    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        self.model.sorted_rows(rows, keys)
    }

    fn copied_cells(
        &self,
        cells: &SheetArea,
        is_values: bool,
    ) -> Result<CopiedCells, ChangeRefusal> {
        self.model.copied_cells(cells, is_values)
    }

    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Result<SeriesCells, ChangeRefusal> {
        self.model.series_after(source, copied, target, rule)
    }

    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Result<StyleRuns, ChangeRefusal> {
        self.model
            .styles_after_paste(sheet_id, pasted, parts, keeps_locks)
    }

    fn formula_fault(&self, text: &str) -> Option<String> {
        self.model.formula_fault(text)
    }

    fn formula_at<'t>(
        &self,
        sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Cow<'t, str> {
        self.model.formula_at(sheet_id, text, written_at, at)
    }

    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        self.model.check_changes(changes)
    }
}

impl EditableWorkbook for ModelInSteps<'_> {
    /// The model has no undo of moves.
    fn note_closed_by_own_move(&mut self, _cells: &[SheetArea]) {}

    fn make(&mut self, compared: Compared<Vec<AllowedChange>>) -> Result<(), ChangeRefusal> {
        let changes = compared.into_inner();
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
        self.model.version = self.model.version.next();
        Ok(FinishedEdit {
            version: self.model.version,
            changed_objects: ObjectChanges::default(),
            changed_settings: Vec::new(),
        })
    }

    fn take_back(self) {
        *self.model = self.before;
    }
}
