//! The workbook as `applyEdits` plans and makes a list of edits in it.

use std::borrow::Cow;
use std::cell::RefCell;

use sheetwrite_base::{Area, CellPos, Lines};
use sheetwrite_document::{
    AllowedChange, BlockSize, CalculatedCells, CellBlock, CellInput, Change, ChangeRefusal,
    CopiedCells, CopiedStyles, CopyOperation, DocumentObject, EditableWorkbook, EditedSheet,
    EditedWorkbook, FillRule, FinishedEdit, Follows, Font, Formula, FormulaReference,
    FormulaReferences, FrozenPanes, LockState, NewIds, NoOrder, NoTyping, ObjectId, ObjectKey,
    ObjectScope, ObjectType, Operands, Permissions, ProtectedRange, ProtectedWorkbook, RowOrder,
    RowsToRemove, RuleAnswer, RuleValue, SettingsChange, SheetArea, SheetId, SheetProtection,
    SortKeys, Style, StyleId, StyleRuns, Table, Tabs, TriedCell, TypedCells, UndoList,
    UndoableWorkbook,
};

use crate::calc::parse;
use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::formula_rewrite::{translate_formula, turned_formula};
use crate::sheet_handle::SheetHandle;
use crate::store::edits::changes_in_steps::ChangesInSteps;
use crate::store::edits::made_changes::MadeChanges;
use crate::store::edits::paste_operations::calculated;
use crate::store::edits::room::rect_of;
use crate::store::edits::typing::ReadTyping;
use crate::store::pivots::STATUS_STRIDE;
use crate::store::CellStore;

/// The workbook while a list of edits is planned and made. Dropped before
/// [`EditableWorkbook::finish`], it leaves everything as it was.
pub(crate) struct OpenWorkbook<'s> {
    /// Reading can calculate, and a new value stands in its cell for as long as a
    /// rule looks at it.
    steps: RefCell<ChangesInSteps<'s>>,
    permissions: &'s Permissions,
    new_ids: &'s NewIds,
    read_typing: &'s ReadTyping<'s>,
    made: &'s mut Option<MadeEdit>,
}

/// What [`EditableWorkbook::finish`] leaves for the list of what the user can undo,
/// which isn't part of the store.
#[derive(Debug)]
pub(crate) struct MadeEdit {
    pub changes: MadeChanges,
    pub undo_list: UndoList,
}

impl<'s> OpenWorkbook<'s> {
    /// `made` is written when the edit is finished, and stays as it is when nothing
    /// was changed.
    pub(crate) fn new(
        steps: ChangesInSteps<'s>,
        permissions: &'s Permissions,
        new_ids: &'s NewIds,
        read_typing: &'s ReadTyping<'s>,
        made: &'s mut Option<MadeEdit>,
    ) -> Self {
        Self {
            steps: RefCell::new(steps),
            permissions,
            new_ids,
            read_typing,
            made,
        }
    }

    fn read<T>(&self, question: impl FnOnce(&CellStore) -> T) -> T {
        question(self.steps.borrow().store())
    }

    /// A lock or a rule must not take a formula without a result for a blank cell,
    /// so what waits is calculated first.
    fn read_results<T>(&self, question: impl FnOnce(&mut CellStore) -> T) -> T {
        question(self.steps.borrow_mut().calculated_store())
    }
}

const fn place(at: CellPos) -> (u32, u32) {
    (at.row.index(), at.col.index())
}

impl FormulaReferences for OpenWorkbook<'_> {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        self.read(|store| store.object_formulas().with_references(formula, replace))
    }
}

impl ProtectedWorkbook for OpenWorkbook<'_> {
    fn protected_ranges(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ProtectedRange> {
        self.read(|store| {
            let found = store
                .objects_on(sheet_id, ObjectType::ProtectedRange, areas)
                .into_iter();
            found.filter_map(protected_range).cloned().collect()
        })
    }

    fn locks_sheets(&self) -> bool {
        self.read(|store| {
            let settings = store.document().workbook_settings();
            settings
                .protection
                .as_ref()
                .is_some_and(|own| own.locks_sheets)
        })
    }

    fn sheet_protection(&self, sheet_id: &SheetId) -> Option<SheetProtection> {
        self.read(|store| {
            let settings = store.objects.document().settings(sheet_id)?;
            settings.protection.clone()
        })
    }

    fn locked_by_format(&self, area: &SheetArea) -> Vec<Area> {
        self.read_results(|store| store.locked_by_format(area))
    }

    fn permissions(&self) -> &Permissions {
        self.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        self
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        self.read(|store| store.names_all_it_reads(formula))
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        self.read(|store| store.is_same_across_row(formula))
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| {
                store.lock_states(handle, lock, place(written_at), area)
            })
        })
    }
}

impl EditedWorkbook for OpenWorkbook<'_> {
    fn local_revision(&self) -> u32 {
        self.read(CellStore::local_revision)
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        self.read(|store| store.edited_sheet(store.sheet_called(typed_name)?))
    }

    fn tabs(&self) -> Tabs {
        self.read(|store| store.document().tabs().clone())
    }

    fn new_sheet_id(&self) -> SheetId {
        self.new_ids.next_of_sheet()
    }

    fn frozen_panes(&self, sheet_id: &SheetId) -> FrozenPanes {
        self.read(|store| {
            let settings = store.objects.document().settings(sheet_id);
            settings.map(|own| own.frozen).unwrap_or_default()
        })
    }

    fn plain_font(&self) -> Font {
        self.read(|store| store.styles.plain().font.clone())
    }

    fn has_settings(&self, sheet_id: &SheetId, change: &SettingsChange) -> bool {
        self.read(|store| store.objects.document().has_settings(sheet_id, change))
    }

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject> {
        self.read(|store| store.document().objects().object(key).cloned())
    }

    fn new_object_id(&self) -> ObjectId {
        self.new_ids.next()
    }

    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<DocumentObject> {
        self.read(|store| {
            let found = store.objects_on(sheet_id, object_type, areas);
            found.into_iter().cloned().collect()
        })
    }

    fn tables(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<Table> {
        self.read(|store| {
            let found = store
                .objects_on(sheet_id, ObjectType::Table, areas)
                .into_iter();
            found.filter_map(table).cloned().collect()
        })
    }

    fn rows_to_remove(&self, sheet_id: &SheetId, rows: Lines) -> RowsToRemove {
        self.read(|store| store.objects.document().rows_to_remove(sheet_id, rows))
    }

    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| {
                store.rule_values(handle, formula, place(written_at), cells)
            })
        })
    }

    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| {
                store.list_answers(handle, source, place(written_at), cells)
            })
        })
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        // Calculating for each edit of a list would cost far more than the edit.
        let has_none =
            self.read(|store| store.pivots.is_none() && !(is_clear && store.can_have_spills()));
        if has_none {
            return None;
        }

        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id)?;
            let is_hit = |pivot: &Area| areas.iter().any(|area| pivot.intersects(*area));
            if let Some(area) = store.pivot_areas(sheet).into_iter().find(is_hit) {
                return Some(CalculatedCells::Pivot { id: None, area });
            }
            if !is_clear {
                return None;
            }

            // With its formula, a spill can go.
            let keeps_formula =
                |spill: &Area| !areas.iter().any(|area| area.contains(spill.first()));
            let mut spills = areas
                .iter()
                .flat_map(|area| store.spills_over(sheet, *area));
            let area = spills.find(keeps_formula)?;
            Some(CalculatedCells::Spill { area })
        })
    }

    fn spills(&self, cells: &SheetArea) -> Vec<Area> {
        if self.read(|store| !store.can_have_spills()) {
            return Vec::new();
        }
        self.read_results(|store| {
            // Nothing is known of a sheet that isn't there, so nothing may be sorted.
            let Some(sheet) = store.tabs.with_id(&cells.sheet_id) else {
                return vec![cells.area];
            };
            let met = store.spills_over(sheet, cells.area);
            met.filter(|area| area.first() != area.last()).collect()
        })
    }

    fn merges(&self, cells: &SheetArea) -> Vec<Area> {
        self.read(|store| store.merges_in(cells))
    }

    fn pivots(&self, sheet_id: &SheetId) -> Vec<Area> {
        if self.read(|store| store.pivots.is_none()) {
            return Vec::new();
        }
        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id);
            sheet.map_or_else(Vec::new, |handle| store.pivot_areas(handle))
        })
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        let first = self.read(|store| store.first_cell_not_loaded(area))?;
        Some(Area::new(first, first))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        self.read(|store| store.holds_block(area, block))
    }

    fn first_content(&self, area: &SheetArea) -> Option<CellPos> {
        self.read(|store| store.first_content(area))
    }

    fn has_nothing(&self, area: &SheetArea) -> bool {
        self.read(|store| store.has_nothing(area))
    }

    fn has_object(&self, cells: &SheetArea, object_type: ObjectType) -> bool {
        let scope = ObjectScope::Sheet(cells.sheet_id.clone());
        self.read(|store| {
            let objects = store.objects.document().objects();
            objects.go_with(&scope, object_type, cells.area)
        })
    }

    fn add_styles(&self, styles: &[Option<Style>]) -> Option<Vec<u32>> {
        let mut steps = self.steps.borrow_mut();
        let table = &mut steps.calculated_store().styles;
        let numbers = styles.iter().map(|style| {
            let own = style.clone().map(|format| table.add(format));
            own.unwrap_or(StyleId::NOT_LISTED).number()
        });
        Some(numbers.collect())
    }

    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        self.read_results(|store| store.sorted_rows(rows, keys))
    }

    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        self.read_results(|store| store.typed_cells(cells, text, self.read_typing))
    }

    fn styles_after(&self, cells: &SheetArea, change: Option<&Style>) -> Option<StyleRuns> {
        self.read_results(|store| store.styles_after(cells, change))
    }

    fn copied_cells(&self, cells: &SheetArea, is_values: bool) -> Option<CopiedCells> {
        self.read_results(|store| store.copied_cells(cells, is_values))
    }

    fn content_of(&self, cells: &SheetArea) -> Option<CellBlock> {
        self.read(|store| {
            let sheet = store.tabs.with_id(&cells.sheet_id)?;
            store.copied_content(sheet, cells.area, false).ok()
        })
    }

    fn calculated(
        &self,
        operation: CopyOperation,
        operands: &[Operands<'_>],
    ) -> Vec<Option<CellInput<'static>>> {
        let results = operands.iter().map(|pair| calculated(operation, pair));
        results.collect()
    }

    fn series_after(
        &self,
        source: Area,
        copied: &CopiedCells,
        target: Area,
        rule: &FillRule,
    ) -> Option<Vec<Option<CellInput<'static>>>> {
        self.read(|store| store.series_after(source, copied, target, rule))
    }

    fn styles_after_paste(
        &self,
        sheet_id: &SheetId,
        pasted: &StyleRuns,
        parts: CopiedStyles,
        keeps_locks: bool,
    ) -> Option<StyleRuns> {
        self.read_results(|store| store.styles_after_paste(sheet_id, pasted, parts, keeps_locks))
    }

    fn styles_when_emptied(&self, cells: &SheetArea) -> Vec<Option<u32>> {
        self.read_results(|store| store.styles_when_emptied(cells))
    }

    fn formula_at<'t>(
        &self,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
        follows: Follows,
    ) -> Result<Cow<'t, str>, String> {
        if follows == Follows::Turned {
            return Ok(Cow::Owned(turned_formula(text, written_at, at)));
        }

        if written_at == at {
            return match parse(text) {
                Ok(_) => Ok(Cow::Borrowed(text)),
                Err(reason) => Err(format!("The formula {text} can't be read: {reason}.")),
            };
        }

        let distance = |from: u32, to: u32| to.wrapping_sub(from).cast_signed();
        Ok(Cow::Owned(translate_formula(
            text,
            distance(written_at.row.index(), at.row.index()),
            distance(written_at.col.index(), at.col.index()),
        )))
    }

    fn check_changes(&self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        let steps = self.steps.borrow();
        // The steps can pass the limit already when these changes need no more room.
        steps.check_limits()?;
        let list: Vec<_> = changes
            .into_iter()
            .map(AllowedChange::into_change)
            .collect();
        steps.store().check_changes(&list)
    }
}

impl EditableWorkbook for OpenWorkbook<'_> {
    fn make(&mut self, changes: Vec<AllowedChange>) -> Result<(), ChangeRefusal> {
        self.steps.get_mut().make(changes)
    }

    fn finish(self, undo_list: UndoList) -> Result<FinishedEdit, ChangeRefusal> {
        let revision_before = self.local_revision();
        let mut changes = self.steps.into_inner().finish()?;
        let changed_objects = std::mem::take(&mut changes.changed_objects);
        *self.made = Some(MadeEdit { changes, undo_list });
        Ok(FinishedEdit {
            local_revision: revision_before.wrapping_add(1),
            changed_objects,
        })
    }

    fn take_back(self) {
        self.steps.into_inner().take_back();
    }
}

impl UndoableWorkbook for OpenWorkbook<'_> {
    fn sheet_with_id(&self, sheet_id: &SheetId) -> Option<EditedSheet> {
        self.read(|store| store.edited_sheet(store.tabs.with_id(sheet_id)?))
    }

    fn on_trial<T>(
        &mut self,
        changes: &[Change],
        ask: impl FnOnce(&Self) -> T,
    ) -> Result<T, ChangeRefusal> {
        let steps = self.steps.get_mut();
        let step_count = steps.step_count();
        steps.try_undo(changes)?;

        let answer = ask(self);
        self.steps.get_mut().take_back_to(step_count);
        Ok(answer)
    }
}

const fn protected_range(object: &DocumentObject) -> Option<&ProtectedRange> {
    if let DocumentObject::ProtectedRange(range) = object {
        Some(range)
    } else {
        None
    }
}

const fn table(object: &DocumentObject) -> Option<&Table> {
    if let DocumentObject::Table(table) = object {
        Some(table)
    } else {
        None
    }
}

impl CellStore {
    /// How many edits were made since the workbook was opened.
    pub(crate) const fn local_revision(&self) -> u32 {
        self.edit.commit_count
    }

    fn edited_sheet(&self, handle: SheetHandle) -> Option<EditedSheet> {
        let cells = &self.sheets.get(handle.index())?.cells;

        EditedSheet::new(
            self.tabs.id(handle)?.clone(),
            self.tabs.names()[handle].clone(),
            BlockSize::new(
                u32_from_usize(cells.row_count()),
                u32_from_usize(cells.n_cols()),
            )?,
        )
    }

    pub(super) fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
        areas: &[Area],
    ) -> Vec<&DocumentObject> {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        let objects = self.objects.document().objects();

        objects.meeting(&scope, object_type, areas)
    }

    fn pivot_areas(&self, sheet: SheetHandle) -> Vec<Area> {
        let status = self.pivot_status(sheet.raw());
        let outputs = status.as_chunks::<STATUS_STRIDE>().0.iter();

        outputs
            .filter_map(|&[_, row, column, rows, columns, ..]| {
                let last = (
                    (row + rows).checked_sub(1)?,
                    (column + columns).checked_sub(1)?,
                );
                area_between((row, column), last).filter(|_| rows > 0 && columns > 0)
            })
            .collect()
    }

    pub(super) fn spills_over(
        &self,
        sheet: SheetHandle,
        area: Area,
    ) -> impl Iterator<Item = Area> + '_ {
        let data = self.sheets.get(sheet.index()).into_iter();
        let installed = data.flat_map(move |own| own.spill.installed_over(rect_of(area)));

        installed.filter_map(|range| area_between(range.anchor, (range.row_end, range.col_end)))
    }
}
