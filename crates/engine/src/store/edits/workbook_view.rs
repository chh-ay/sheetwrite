//! The workbook as the plan of a list of edits sees it.

use std::borrow::Cow;
use std::cell::RefCell;

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    BlockSize, CalculatedCells, CellBlock, CellStep, Document, DocumentObject, EditedSheet,
    EditedWorkbook, Formula, FormulaReference, FormulaReferences, LockState, NoRoom, ObjectScope,
    ObjectType, OnDemandObject, Permissions, ProtectedRange, RuleAnswer, RuleValue, SheetArea,
    SheetId, TriedCell, ValidationRule,
};

use crate::calc::parse;
use crate::cell_area::area_between;
use crate::convert::u32_from_usize;
use crate::formula_rewrite::translate_formula;
use crate::store::pivots::STATUS_STRIDE;
use crate::store::CellStore;

/// Answers what planning asks. It changes nothing that a later read can see.
#[derive(Debug)]
pub struct WorkbookView<'w> {
    /// A new value stands in its cell for as long as a rule looks at it.
    store: RefCell<&'w mut CellStore>,
    document: &'w Document,
    permissions: &'w Permissions,
    local_revision: u32,
}

impl<'w> WorkbookView<'w> {
    /// Calculates what waits first: a lock or a rule must not take a formula without
    /// a result for a blank cell.
    pub fn new(
        store: &'w mut CellStore,
        document: &'w Document,
        permissions: &'w Permissions,
        local_revision: u32,
    ) -> Self {
        store.recompute_changed();

        Self {
            store: RefCell::new(store),
            document,
            permissions,
            local_revision,
        }
    }

    fn objects_on(
        &self,
        sheet_id: &SheetId,
        object_type: ObjectType,
    ) -> impl Iterator<Item = &DocumentObject> {
        let scope = ObjectScope::Sheet(sheet_id.clone());
        self.document.objects().iter(&scope, object_type)
    }
}

const fn place(at: CellPos) -> (u32, u32) {
    (at.row.index(), at.col.index())
}

impl FormulaReferences for WorkbookView<'_> {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        let store = self.store.borrow();
        store.object_formulas().with_references(formula, replace)
    }
}

impl EditedWorkbook for WorkbookView<'_> {
    fn local_revision(&self) -> u32 {
        self.local_revision
    }

    fn sheet(&self, typed_name: &str) -> Option<EditedSheet> {
        let store = self.store.borrow();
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
    }

    fn protected_ranges(&self, sheet_id: &SheetId) -> Vec<&ProtectedRange> {
        self.objects_on(sheet_id, ObjectType::ProtectedRange)
            .filter_map(|object| {
                let DocumentObject::ProtectedRange(range) = object else {
                    return None;
                };
                Some(range)
            })
            .collect()
    }

    fn permissions(&self) -> &Permissions {
        self.permissions
    }

    fn formula_references(&self) -> &dyn FormulaReferences {
        self
    }

    fn names_all_it_reads(&self, formula: &Formula) -> bool {
        self.store.borrow().names_all_it_reads(formula)
    }

    fn is_same_across_row(&self, formula: &Formula) -> bool {
        self.store.borrow().is_same_across_row(formula)
    }

    fn lock_states(
        &self,
        sheet_id: &SheetId,
        lock: &Formula,
        written_at: CellPos,
        area: Area,
    ) -> Vec<LockState> {
        let store = self.store.borrow();
        let sheet = store.tabs.with_id(sheet_id);
        sheet.map_or_else(Vec::new, |handle| {
            store.lock_states(handle, lock, place(written_at), area)
        })
    }

    fn validation_rules(&self, sheet_id: &SheetId) -> Vec<&ValidationRule> {
        self.objects_on(sheet_id, ObjectType::ValidationRule)
            .filter_map(|object| {
                let DocumentObject::OnDemand(on_demand) = object else {
                    return None;
                };
                let OnDemandObject::ValidationRule(rule) = on_demand.object() else {
                    return None;
                };
                Some(&**rule)
            })
            .collect()
    }

    fn rule_values(
        &self,
        sheet_id: &SheetId,
        formula: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleValue> {
        let mut store = self.store.borrow_mut();
        let sheet = store.tabs.with_id(sheet_id);
        sheet.map_or_else(Vec::new, |handle| {
            store.rule_values(handle, formula, place(written_at), cells)
        })
    }

    fn list_answers(
        &self,
        sheet_id: &SheetId,
        source: &Formula,
        written_at: CellPos,
        cells: &[TriedCell<'_>],
    ) -> Vec<RuleAnswer> {
        let store = self.store.borrow();
        let sheet = store.tabs.with_id(sheet_id);
        sheet.map_or_else(Vec::new, |handle| {
            store.list_answers(handle, source, place(written_at), cells)
        })
    }

    fn fixed_cells(
        &self,
        sheet_id: &SheetId,
        areas: &[Area],
        is_clear: bool,
    ) -> Option<CalculatedCells> {
        let store = self.store.borrow();
        let sheet = store.tabs.with_id(sheet_id)?;
        let is_hit = |cells: &Area| areas.iter().any(|area| cells.intersects(*area));

        let status = store.pivot_status(sheet.raw());
        let mut pivots = status.as_chunks::<STATUS_STRIDE>().0.iter().filter_map(
            |&[_, row, column, rows, columns, ..]| {
                let last = (
                    (row + rows).checked_sub(1)?,
                    (column + columns).checked_sub(1)?,
                );
                area_between((row, column), last).filter(|_| rows > 0 && columns > 0)
            },
        );
        if let Some(area) = pivots.find(is_hit) {
            return Some(CalculatedCells::Pivot { id: None, area });
        }

        if !is_clear {
            return None;
        }
        // With its formula, a spill can go.
        let keeps_formula = |spill: &Area| !areas.iter().any(|area| area.contains(spill.first()));
        let installed = store.sheets.get(sheet.index())?.spill.installed_ranges();
        let mut spills = installed
            .filter_map(|range| area_between(range.anchor, (range.row_end, range.col_end)));
        let area = spills.find(|spill| is_hit(spill) && keeps_formula(spill))?;
        Some(CalculatedCells::Spill { area })
    }

    fn cells_not_loaded(&self, area: &SheetArea) -> Option<Area> {
        let first = self.store.borrow().first_cell_not_loaded(area)?;
        Some(Area::new(first, first))
    }

    fn holds(&self, area: &SheetArea, block: &CellBlock) -> bool {
        self.store.borrow().holds_block(area, block)
    }

    fn is_blank(&self, area: &SheetArea) -> bool {
        self.store.borrow().is_area_blank(area)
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

    fn check_room(&self, steps: &[CellStep]) -> Result<(), NoRoom> {
        self.store.borrow().check_room_for(steps)
    }
}
