//! The workbook as `applyEdits` plans and makes a list of edits in it.

use std::borrow::Cow;
use std::cell::RefCell;

use sheetwrite_base::{Area, CellPos, Lines};
use sheetwrite_document::{
    book_key, AllowedChange, BlockSize, CalculatedCells, CellBlock, ChangeRefusal, DocumentObject,
    EditableWorkbook, EditedSheet, EditedWorkbook, FinishedEdit, Formula, FormulaReference,
    FormulaReferences, FrozenPanes, LinkReaders, LinkedWorkbook, LockState, NameInLink, NewIds,
    NoOrder, NoTyping, ObjectId, ObjectKey, ObjectScope, ObjectType, OnDemandObject, Permissions,
    ProtectedRange, ProtectedWorkbook, RowOrder, RowsToRemove, RuleAnswer, RuleValue,
    SettingsChange, SheetArea, SheetId, SheetProtection, SortKeys, Style, StyleRuns, Table, Tabs,
    TriedCell, TypedCells, UndoList, ValidationRule,
};

use crate::calc::{is_external_sheet, parse};
use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::formula_rewrite::translate_formula;
use crate::sheet_handle::SheetHandle;
use crate::store::edits::changes_in_steps::{ChangesInSteps, WholeEdit};
use crate::store::edits::linked_sheets::linked_workbooks;
use crate::store::edits::made_changes::MadeChanges;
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "`Workbook::undo` will read it, the next step")
)]
pub(crate) struct MadeEdit {
    pub changes: MadeChanges,
    pub undo_list: UndoList,
}

impl<'s> OpenWorkbook<'s> {
    /// `made` is written when the edit is finished, and stays as it is when nothing
    /// was changed.
    pub(crate) fn new(
        store: &'s mut CellStore,
        permissions: &'s Permissions,
        new_ids: &'s NewIds,
        read_typing: &'s ReadTyping<'s>,
        made: &'s mut Option<MadeEdit>,
    ) -> Self {
        Self {
            steps: RefCell::new(store.changes_in_steps(WholeEdit::New(new_ids))),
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

/// `None` for a sheet of a linked workbook, so that no edit of cells gets to it.
fn edited_sheet(store: &CellStore, sheet: SheetHandle) -> Option<EditedSheet> {
    let name = &store.tabs.names()[sheet];
    if is_external_sheet(name) {
        return None;
    }

    EditedSheet::new(
        store.tabs.id(sheet)?.clone(),
        name.clone(),
        size_of_sheet(store, sheet)?,
    )
}

fn size_of_sheet(store: &CellStore, sheet: SheetHandle) -> Option<BlockSize> {
    let cells = &store.sheets.get(sheet.index())?.cells;
    BlockSize::new(
        u32_from_usize(cells.row_count()),
        u32_from_usize(cells.n_cols()),
    )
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
        self.read(|store| store.edit.commit_count)
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        self.read(|store| edited_sheet(store, store.sheet_called(typed_name)?))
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

    fn has_settings(&self, sheet_id: &SheetId, change: &SettingsChange) -> bool {
        self.read(|store| store.objects.document().has_settings(sheet_id, change))
    }

    fn object(&self, key: &ObjectKey) -> Option<DocumentObject> {
        self.read(|store| store.document().objects().object(key).cloned())
    }

    fn linked_workbook_called(&self, name: &NameInLink) -> Option<LinkedWorkbook> {
        let key = book_key(name);
        self.read(|store| {
            let mut linked = linked_workbooks(store.document());
            linked
                .find(|workbook| book_key(&workbook.name) == key)
                .cloned()
        })
    }

    fn readers_of_linked_workbook(&self, name: &str) -> LinkReaders {
        self.read_results(|store| {
            let readers = store.readers_of_linked_workbook(name);
            let cells = readers.cells.into_iter();
            LinkReaders {
                cells: cells
                    .filter_map(|(sheet, area)| Some((edited_sheet(store, sheet)?, area)))
                    .collect(),
                names: readers.names,
            }
        })
    }

    fn shown_values(&self, cells: &SheetArea) -> Option<CellBlock> {
        self.read_results(|store| {
            let sheet = store.tabs.with_id(&cells.sheet_id)?;
            store.shown_block(sheet, cells.area)
        })
    }

    fn cells_of_linked_sheet(&self, sheet_id: &SheetId) -> Option<Area> {
        self.read(|store| {
            let size = size_of_sheet(store, store.tabs.with_id(sheet_id)?)?;
            area_between((0, 0), (size.rows.get() - 1, size.columns.get() - 1))
        })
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

    fn sorted_rows(&self, rows: &SheetArea, keys: &SortKeys) -> Result<RowOrder, NoOrder> {
        self.read_results(|store| store.sorted_rows(rows, keys))
    }

    fn typed_cells(&self, cells: &SheetArea, text: &str) -> Result<Vec<TypedCells>, NoTyping> {
        self.read_results(|store| store.typed_cells(cells, text, self.read_typing))
    }

    fn styles_after(&self, cells: &SheetArea, change: Option<&Style>) -> Option<StyleRuns> {
        self.read_results(|store| store.styles_after(cells, change))
    }

    fn formula_at<'t>(
        &self,
        _sheet_id: &SheetId,
        text: &'t str,
        written_at: CellPos,
        at: CellPos,
    ) -> Result<Cow<'t, str>, String> {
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

fn validation_rule(object: &DocumentObject) -> Option<&ValidationRule> {
    if let OnDemandObject::ValidationRule(rule) = object.on_demand()? {
        Some(rule)
    } else {
        None
    }
}

impl CellStore {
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

    fn spills_over(&self, sheet: SheetHandle, area: Area) -> impl Iterator<Item = Area> + '_ {
        let data = self.sheets.get(sheet.index()).into_iter();
        let installed = data.flat_map(move |own| own.spill.installed_over(rect_of(area)));

        installed.filter_map(|range| area_between(range.anchor, (range.row_end, range.col_end)))
    }
}
