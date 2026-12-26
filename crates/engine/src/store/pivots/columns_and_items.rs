//! What one needs to set up a pivot: where it stands, the columns of its source, and the items of
//! a field.

use sheetwrite_base::{Area, CellPos, Col, Row};
use sheetwrite_document::{
    ColumnId, ItemsWithoutData, ObjectId, ObjectKey, ObjectScope, ObjectType, PivotDatePart,
    PivotFieldId, PivotFieldSource, PivotSheetColumn, PivotSource, SheetArea,
};

use super::memory::{ListedField, PivotMemory, SlicerItem};
use super::source::OpenSource;
use super::SourceRef;
use crate::convert::u32_from_usize;
use crate::pivot::{source_fields, PivotColumnKind};
use crate::store::CellStore;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PivotSourceColumn {
    /// As a field of the pivot names it.
    pub source: PivotFieldSource,
    pub name: String,
    pub kind: PivotColumnKind,
    /// How Excel groups the column by itself if its numbers are dates. Empty for other columns.
    pub date_parts: Vec<PivotDatePart>,
}

impl CellStore {
    /// The cells that a pivot shows, or those that it needs while something is in their way.
    /// `None` when there is no such pivot, or its start is outside of the sheet.
    pub fn pivot_area(&self, id: &ObjectId) -> Option<SheetArea> {
        let shown = self.pivot_in_cells(id.as_str())?.attempt?;
        let sheet_id = &self.pivot_of_document(id.as_str())?.start_cell.sheet_id;
        let corner = |row: u32, column: u32| {
            Some(CellPos {
                row: Row::new(row)?,
                col: Col::new(column)?,
            })
        };
        let (first_row, first_column) = shown.anchor;
        Some(SheetArea {
            sheet_id: sheet_id.clone(),
            area: Area::new(
                corner(first_row, first_column)?,
                corner(shown.row_end, shown.col_end)?,
            ),
        })
    }

    /// Reads the whole source. For the data model, only the columns that are fields of the pivot.
    /// `None` when there is no such pivot, or its source is gone.
    pub fn pivot_columns(&self, id: &ObjectId) -> Option<Vec<PivotSourceColumn>> {
        let built_from = &self.pivot_in_cells(id.as_str())?.calculation.built_from;
        let source = OpenSource::open(built_from, self.model_rows()).ok()?;
        let columns = source_fields(&source).into_iter().enumerate();
        let named = columns.map(|(place, column)| {
            Some(PivotSourceColumn {
                source: self.source_column(id, &built_from.plan.source, place)?,
                name: column.name,
                kind: column.kind,
                date_parts: column
                    .date_parts
                    .iter()
                    .map(|part| part.in_document())
                    .collect(),
            })
        });
        named.collect()
    }

    fn source_column(
        &self,
        pivot: &ObjectId,
        source: &SourceRef,
        place: usize,
    ) -> Option<PivotFieldSource> {
        let of_document = &self.pivot_of_document(pivot.as_str())?.source;

        match (of_document, source) {
            (PivotSource::Cells(cells), _) => {
                let column = cells.area.first().col.index() + u32_from_usize(place);
                Some(PivotFieldSource::CellsColumn(PivotSheetColumn {
                    sheet_id: cells.sheet_id.clone(),
                    column: Col::new(column)?,
                }))
            }
            (PivotSource::Table(id), _) => {
                let table = self.model_rows().table(id.as_str())?;
                let column = ColumnId::new(&table.columns.get(place)?.id)?;
                Some(PivotFieldSource::TableColumn(column))
            }
            (PivotSource::Model(_), SourceRef::Model { fields, .. }) => {
                Some(PivotFieldSource::ModelColumn(fields.get(place)?.clone()))
            }
            (PivotSource::Model(_) | PivotSource::Broken(_), _) => None,
        }
    }

    /// All items of `field`, whatever is filtered, and which of them the pivot keeps. `None` when
    /// there is no such pivot or field, or its source is gone.
    pub fn pivot_items(
        &self,
        id: &ObjectId,
        field: &PivotFieldId,
        memory: &mut PivotMemory,
    ) -> Option<Vec<SlicerItem>> {
        let pivot = self.pivot_of_document(id.as_str())?;
        pivot.fields.get(field)?;
        let asker = ObjectKey {
            scope: ObjectScope::Workbook,
            object_type: ObjectType::Pivot,
            id: id.clone(),
        };
        let listed = ListedField {
            by: &asker,
            field,
            is_descending: false,
            without_data: Some(ItemsWithoutData::Shown),
            own_filter: pivot.filters.get(field),
        };
        self.listed_items(&listed, pivot, pivot, memory)
    }
}
