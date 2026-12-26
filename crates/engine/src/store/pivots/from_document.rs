//! The pivots that the document has. The registry follows it at every change, so that nothing
//! which asks for pivots misses one; what they show is planned before the next calculation.

use std::rc::Rc;

use sheetwrite_document::{
    DocumentObject, ObjectChanges, ObjectId, ObjectKey, ObjectScope, ObjectType, OnDemandObject,
    Pivot as DocumentPivot, PivotFieldSource, PivotSource, SheetArea,
};

use super::built_from::PivotPlan;
use super::shown::{note_pivot, PivotsBeforeEdit};
use super::{Pivot, SheetPivot, SourceRef};
use crate::pivot::PivotDefinition;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellKey, FormulaError};

struct PlacedPivot {
    sheet: SheetHandle,
    id: String,
    anchor: CellKey,
}

pub(super) fn pivot_of(object: &DocumentObject) -> Option<&DocumentPivot> {
    let OnDemandObject::Pivot(pivot) = object.on_demand()? else {
        return None;
    };
    Some(pivot)
}

impl CellStore {
    /// `undo` says which pivots have changed; `None` when cells have moved.
    pub(in crate::store) fn follow_pivots(&mut self, undo: Option<&ObjectChanges>) {
        let mut wanted = self.pivots_of_document();
        let has_some = self.pivots.as_deref().is_some_and(|registry| {
            let mut pivots = registry.sheets.values().flatten();
            pivots.any(|pivot| pivot.saved.is_of_document)
        });
        if wanted.is_empty() && !has_some {
            return;
        }

        let mut registry = self.pivots.take().unwrap_or_default();
        for (&sheet, pivots) in &mut registry.sheets {
            pivots.retain_mut(|pivot| {
                let is_own = pivot.saved.is_of_document;
                let place = wanted
                    .iter()
                    .position(|own| is_own && own.sheet == sheet && own.id == pivot.saved.id);
                let anchor = place.map(|at| wanted.swap_remove(at).anchor);
                let notes = registry.before_edit.as_mut();
                !is_own || self.place_pivot(notes, sheet, pivot, anchor)
            });
        }

        for PlacedPivot { sheet, id, anchor } in wanted {
            let saved = SheetPivot {
                id,
                anchor,
                is_of_document: true,
            };
            let on_sheet = registry.sheets.entry(sheet).or_default();
            on_sheet.push(Pivot::new(saved, Rc::new(PivotPlan::nothing())));
            self.sheets[sheet].formulas.mark_cell_dirty(anchor);
        }
        registry.sheets.retain(|_, pivots| !pivots.is_empty());
        registry.planned_revision = None;

        let is_in_use = !registry.sheets.is_empty() || registry.before_edit.is_some();
        self.pivots = is_in_use.then_some(registry);
        self.mark_changed_pivots(undo);
    }

    fn pivots_of_document(&self) -> Vec<PlacedPivot> {
        let objects = self.document().objects();
        let pivots = objects.iter(&ObjectScope::Workbook, ObjectType::Pivot);
        let placed = pivots.filter_map(pivot_of).filter_map(|pivot| {
            let (sheet, anchor) = self.place_of(pivot)?;
            let id = pivot.id.as_str().to_owned();
            Some(PlacedPivot { sheet, id, anchor })
        });
        placed.collect()
    }

    fn place_of(&self, pivot: &DocumentPivot) -> Option<(SheetHandle, CellKey)> {
        let start = &pivot.start_cell;
        let sheet = self.tabs.with_id(&start.sheet_id)?;
        Some((sheet, (start.cell.row.index(), start.cell.col.index())))
    }

    /// The old output goes, also after a cut or a sort, which leave calculated cells where they
    /// were. `anchor` is `None` for a pivot that the document no longer has; returns whether it
    /// has it.
    fn place_pivot(
        &mut self,
        notes: Option<&mut PivotsBeforeEdit>,
        sheet: SheetHandle,
        pivot: &mut Pivot,
        anchor: Option<CellKey>,
    ) -> bool {
        if anchor == Some(pivot.saved.anchor) {
            return true;
        }

        let was_waiting = pivot.is_waiting();
        note_pivot(notes, sheet, pivot, was_waiting);
        self.remove_pivot_output(sheet, pivot.saved.anchor);
        if let Some(moved_to) = anchor {
            pivot.saved.anchor = moved_to;
            pivot.layout = None;
            pivot.attempt = None;
            pivot.calculation.pending.rebuild = true;
            pivot.readmit = true;
        }
        anchor.is_some()
    }

    /// So that the next calculation looks at them, also when no cell has changed.
    fn mark_changed_pivots(&mut self, undo: Option<&ObjectChanges>) {
        for (key, _) in undo.into_iter().flat_map(ObjectChanges::iter) {
            let changed = self.document().objects().object(key).and_then(pivot_of);
            if let Some((sheet, anchor)) = changed.and_then(|pivot| self.place_of(pivot)) {
                self.sheets[sheet].formulas.mark_cell_dirty(anchor);
            }
        }
    }

    pub(super) fn pivot_of_document(&self, id: &str) -> Option<&DocumentPivot> {
        let key = ObjectKey {
            scope: ObjectScope::Workbook,
            object_type: ObjectType::Pivot,
            id: ObjectId::new(id)?,
        };
        pivot_of(self.document().objects().object(&key)?)
    }

    pub(super) fn plan_of_document(&self, id: &str) -> Result<PivotPlan, FormulaError> {
        self.plan_of(self.pivot_of_document(id).ok_or(FormulaError::Ref)?)
    }

    pub(super) fn plan_of(&self, pivot: &DocumentPivot) -> Result<PivotPlan, FormulaError> {
        match &pivot.source {
            PivotSource::Cells(cells) => self.plan_over_cells(pivot, cells),
            PivotSource::Table(table) => self.plan_over_table(pivot, table),
            PivotSource::Model(table) => plan_over_model(pivot, table),
            PivotSource::Broken(_) => Ok(PivotPlan {
                source: SourceRef::Invalid,
                definition: PivotDefinition::of(pivot, |_| None)?,
            }),
        }
    }

    fn plan_over_cells(
        &self,
        pivot: &DocumentPivot,
        cells: &SheetArea,
    ) -> Result<PivotPlan, FormulaError> {
        let (first, last) = (cells.area.first(), cells.area.last());
        let definition = PivotDefinition::of(pivot, |field| {
            let PivotFieldSource::CellsColumn(own) = field else {
                return None;
            };
            let place = own.column.index().checked_sub(first.col.index())?;
            usize::try_from(place).ok()
        })?;

        let source = match self.tabs.with_id(&cells.sheet_id) {
            Some(sheet) => SourceRef::Range {
                sheet,
                rows: (first.row.index(), last.row.index()),
                columns: (first.col.index(), last.col.index()),
            },
            None => SourceRef::Invalid,
        };
        Ok(PivotPlan { source, definition })
    }

    fn plan_over_table(
        &self,
        pivot: &DocumentPivot,
        id: &ObjectId,
    ) -> Result<PivotPlan, FormulaError> {
        let model_rows = self.model_rows();
        let table = model_rows.table(id.as_str()).ok_or(FormulaError::Ref)?;
        let definition = PivotDefinition::of(pivot, |field| {
            let PivotFieldSource::TableColumn(own) = field else {
                return None;
            };
            let mut columns = table.columns.iter();
            columns.position(|column| column.id == own.as_str())
        })?;

        Ok(PivotPlan {
            source: SourceRef::Table(id.as_str().to_owned()),
            definition,
        })
    }
}

/// The source has only the columns that the pivot names, in the order of its fields.
fn plan_over_model(pivot: &DocumentPivot, table: &ObjectId) -> Result<PivotPlan, FormulaError> {
    let mut fields = Vec::new();
    for field in pivot.fields.as_slice() {
        if let PivotFieldSource::ModelColumn(column) = &field.source {
            fields.push(column.clone());
        }
    }
    let definition = PivotDefinition::of(pivot, |field| {
        let PivotFieldSource::ModelColumn(own) = field else {
            return None;
        };
        fields.iter().position(|column| column == own)
    })?;

    Ok(PivotPlan {
        source: SourceRef::Model {
            table: table.as_str().to_owned(),
            fields,
        },
        definition,
    })
}
