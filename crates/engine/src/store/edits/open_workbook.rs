//! The workbook as `applyEdits` plans and makes a list of edits in it.

use std::borrow::Cow;
use std::cell::RefCell;

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    Areas, BlockSize, CalculatedCells, CellBlock, Change, ChangeRefusal, DocumentObject,
    EditableWorkbook, EditedSheet, EditedWorkbook, Formula, FormulaReference, FormulaReferences,
    LockState, ObjectScope, ObjectType, OnDemandObject, Permissions, ProtectedRange,
    ProtectedWorkbook, RuleAnswer, RuleValue, SheetArea, SheetId, TriedCell, UndoList,
    ValidationRule,
};

use crate::calc::parse;
use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::formula_rewrite::translate_formula;
use crate::sheet_handle::SheetHandle;
use crate::store::edits::changes_in_steps::ChangesInSteps;
use crate::store::edits::made_changes::MadeChanges;
use crate::store::pivots::STATUS_STRIDE;
use crate::store::{CellStore, DirtyRect};

/// The workbook while a list of edits is planned and made. Dropped before
/// [`EditableWorkbook::finish`], it leaves everything as it was.
#[derive(Debug)]
pub struct OpenWorkbook<'s> {
    /// Reading can calculate, and a new value stands in its cell for as long as a
    /// rule looks at it.
    steps: RefCell<ChangesInSteps<'s>>,
    permissions: &'s Permissions,
    local_revision: u32,
    made: &'s mut Option<MadeEdit>,
}

/// What [`EditableWorkbook::finish`] leaves for the list of what the user can undo,
/// which isn't part of the store.
#[derive(Debug)]
pub struct MadeEdit {
    pub changes: MadeChanges,
    pub undo_list: UndoList,
}

impl<'s> OpenWorkbook<'s> {
    /// `made` is written when the edit is finished, and stays as it is when nothing
    /// was changed.
    pub fn new(
        store: &'s mut CellStore,
        permissions: &'s Permissions,
        local_revision: u32,
        made: &'s mut Option<MadeEdit>,
    ) -> Self {
        Self {
            steps: RefCell::new(store.changes_in_steps()),
            permissions,
            local_revision,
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
            let ranges = store.objects_on(sheet_id, ObjectType::ProtectedRange);
            ranges
                .filter_map(protected_range)
                .filter(|range| meets(&range.areas, areas))
                .cloned()
                .collect()
        })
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

    fn has_calculated_cells(&self, area: &SheetArea) -> bool {
        self.read_results(|store| store.has_calculated_cells(area))
    }
}

impl EditedWorkbook for OpenWorkbook<'_> {
    fn local_revision(&self) -> u32 {
        self.local_revision
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        self.read(|store| {
            let handle = store.sheet_called(typed_name)?;
            let cells = &store.sheets.get(handle.index())?.cells;

            Some(EditedSheet {
                sheet_id: store.tabs.id(handle)?.clone(),
                name: store.tabs.names()[handle].clone(),
                size: BlockSize::new(
                    u32_from_usize(cells.row_count()),
                    u32_from_usize(cells.n_cols()),
                )?,
            })
        })
    }

    fn validation_rules(&self, sheet_id: &SheetId, areas: &[Area]) -> Vec<ValidationRule> {
        self.read(|store| {
            let rules = store.objects_on(sheet_id, ObjectType::ValidationRule);
            rules
                .filter_map(validation_rule)
                .filter(|rule| meets(&rule.areas, areas))
                .cloned()
                .collect()
        })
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
        let is_hit = |cells: &Area| areas.iter().any(|area| cells.intersects(*area));
        // With its formula, a spill can go.
        let keeps_formula = |spill: &Area| !areas.iter().any(|area| area.contains(spill.first()));

        self.read_results(|store| {
            let sheet = store.tabs.with_id(sheet_id)?;
            if let Some(area) = store.pivot_areas(sheet).into_iter().find(is_hit) {
                return Some(CalculatedCells::Pivot { id: None, area });
            }
            if !is_clear {
                return None;
            }

            let mut spills = store.spill_areas(sheet);
            let area = spills.find(|spill| is_hit(spill) && keeps_formula(spill))?;
            Some(CalculatedCells::Spill { area })
        })
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        let first = self.read(|store| store.first_cell_not_loaded(area))?;
        Some(Area::new(first, first))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        self.read(|store| store.holds_block(area, block))
    }

    fn is_blank(&self, area: &SheetArea) -> bool {
        self.read(|store| store.is_area_blank(area))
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

    fn check_changes(&self, changes: &[Change]) -> Result<(), ChangeRefusal> {
        let steps = self.steps.borrow();
        // The steps can pass the limit already when these changes need no more room.
        steps.check_limits()?;
        steps.store().check_changes(changes)
    }
}

impl EditableWorkbook for OpenWorkbook<'_> {
    fn make(&mut self, changes: Vec<Change>) -> Result<(), ChangeRefusal> {
        self.steps.get_mut().make(&changes)
    }

    fn finish(self, undo_list: UndoList) -> Result<u32, ChangeRefusal> {
        let changes = self.steps.into_inner().finish()?;
        *self.made = Some(MadeEdit { changes, undo_list });
        Ok(self.local_revision + 1)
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

fn validation_rule(object: &DocumentObject) -> Option<&ValidationRule> {
    if let OnDemandObject::ValidationRule(rule) = object.on_demand()? {
        Some(rule)
    } else {
        None
    }
}

fn meets(own: &Areas, areas: &[Area]) -> bool {
    let mut own_areas = own.as_slice().iter();
    own_areas.any(|cells| areas.iter().any(|area| area.intersects(*cells)))
}

impl CellStore {
    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &DocumentObject> {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        self.objects.document().objects().iter(&scope, object_type)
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

    fn spill_areas(&self, sheet: SheetHandle) -> impl Iterator<Item = Area> + '_ {
        let data = self.sheets.get(sheet.index()).into_iter();
        let installed = data.flat_map(|own| own.spill.installed_ranges());

        installed.filter_map(|range| area_between(range.anchor, (range.row_end, range.col_end)))
    }

    fn has_calculated_cells(&self, cells: &SheetArea) -> bool {
        let Some(sheet) = self.tabs.with_id(&cells.sheet_id) else {
            return false;
        };
        let (first, last) = (cells.area.first(), cells.area.last());
        let rect = DirtyRect {
            row_start: first.row.index(),
            col_start: first.col.index(),
            row_end: last.row.index(),
            col_end: last.col.index(),
        };

        let mut formulas = self.sheets[sheet]
            .formulas
            .iter_in(rect, &self.formula_slots);
        let mut spills = self.spill_areas(sheet);
        formulas.next().is_some()
            || spills.any(|spill| spill.intersects(cells.area))
            || self
                .pivot_areas(sheet)
                .iter()
                .any(|pivot| pivot.intersects(cells.area))
    }
}
