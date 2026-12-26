//! What stands in one cell of a pivot, and which rows are behind it.

use sheetwrite_document::{ObjectId, PivotFieldId, PivotValueId, SheetCell};

use super::Pivot;
use crate::convert::usize_from_u32;
use crate::pivot::{CellArea, CellPath, GroupPair, PivotCache, PlannedIds};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellKey, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct PivotCell {
    pub pivot_id: ObjectId,
    pub part: PivotCellPart,
    /// Which value it shows or names.
    pub value_id: Option<PivotValueId>,
    /// The items of its line, outermost first. A subtotal has only those that it sums up, and a
    /// grand total none.
    pub row_items: Vec<PivotCellItem>,
    pub column_items: Vec<PivotCellItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PivotCellItem {
    pub field_id: PivotFieldId,
    pub item: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PivotCellPart {
    /// Its caption or what it keeps.
    ReportFilter(PivotFieldId),
    /// `None` is "Row Labels", which stands for all row fields.
    RowCaption(Option<PivotFieldId>),
    ColumnCaption(Option<PivotFieldId>),
    ValueCaption,
    /// Of an item or its subtotal; `None` of the grand total.
    RowLabel(Option<PivotFieldId>),
    ColumnLabel(Option<PivotFieldId>),
    Value,
    Blank,
    /// The pivot shows why it has no output.
    Error,
}

impl CellStore {
    /// `None` where no pivot of the document stands.
    pub fn pivot_cell(&self, at: &SheetCell) -> Option<PivotCell> {
        let (pivot, cell) = self.pivot_of_document_at(at)?;
        let mut found = PivotCell {
            pivot_id: ObjectId::new(&pivot.saved.id)?,
            part: PivotCellPart::Error,
            value_id: None,
            row_items: Vec::new(),
            column_items: Vec::new(),
        };
        if pivot.error().is_some() {
            return (cell == pivot.saved.anchor).then_some(found);
        }

        let (cache, path) = self.path_to(pivot, cell)?;
        let ids = &pivot.calculation.built_from.plan.definition.ids;
        let row = cell.0 - pivot.saved.anchor.0;
        found.part = part_of(&path, row, ids)?;
        found.value_id = path.slot.and_then(|slot| ids.values.get(slot)).cloned();
        found.row_items = items_of(cache, true, path.row_group, &ids.rows);
        found.column_items = items_of(cache, false, path.col_group, &ids.columns);
        Some(found)
    }

    /// As in Excel's Show Details: the rows of the source that the value sums up, counted from its
    /// first row of data. For the data model they are those of the table that the pivot starts
    /// from. `None` where no value of a pivot stands.
    pub fn rows_behind(&self, at: &SheetCell) -> Option<Vec<u32>> {
        let (pivot, cell) = self.pivot_of_document_at(at)?;
        let (cache, path) = self.path_to(pivot, cell)?;
        if path.area != CellArea::Value {
            return None;
        }

        let groups = GroupPair {
            row: path.row_group?,
            column: path.col_group?,
        };
        Some(cache.detail_rows(groups))
    }

    /// It can show an error in place of its output.
    pub(super) fn pivot_showing(&self, sheet: SheetHandle, cell: CellKey) -> Option<&Pivot> {
        let mut pivots = self.pivots.as_deref()?.sheets.get(&sheet)?.iter();
        pivots.find(|pivot| pivot.attempt.is_some_and(|attempt| attempt.contains(cell)))
    }

    fn pivot_of_document_at(&self, at: &SheetCell) -> Option<(&Pivot, CellKey)> {
        let sheet = self.tabs.with_id(&at.sheet_id)?;
        let cell = (at.cell.row.index(), at.cell.col.index());
        let pivot = self.pivot_showing(sheet, cell)?;
        pivot.saved.is_of_document.then_some((pivot, cell))
    }

    /// `None` while the pivot shows an error.
    fn path_to<'s>(
        &'s self,
        pivot: &'s Pivot,
        cell: CellKey,
    ) -> Option<(&'s PivotCache, CellPath)> {
        let (cache, layout) = self.answers_of(pivot)?;
        let anchor = pivot.saved.anchor;
        let row = usize_from_u32(cell.0 - anchor.0);
        let column = usize_from_u32(cell.1 - anchor.1);
        Some((cache, cache.cell_path(layout, row, column)))
    }
}

/// `None` beside the output, such as right of the report filters. `row` counts from the first row
/// of the output, where each report filter has one.
fn part_of(path: &CellPath, row: u32, ids: &PlannedIds) -> Option<PivotCellPart> {
    let field = path.field.map(|(is_on_rows, depth)| {
        let fields = if is_on_rows { &ids.rows } else { &ids.columns };
        fields[usize_from_u32(depth) - 1].clone()
    });
    Some(match path.area {
        CellArea::Outside => return None,
        CellArea::Page => {
            PivotCellPart::ReportFilter(ids.report_filters[usize_from_u32(row)].clone())
        }
        CellArea::RowHeader => PivotCellPart::RowCaption(field),
        CellArea::ColumnHeader => PivotCellPart::ColumnCaption(field),
        CellArea::ValueHeader => PivotCellPart::ValueCaption,
        CellArea::RowLabel => PivotCellPart::RowLabel(field),
        CellArea::ColumnLabel => PivotCellPart::ColumnLabel(field),
        CellArea::Value => PivotCellPart::Value,
        CellArea::Blank => PivotCellPart::Blank,
    })
}

fn items_of(
    cache: &PivotCache,
    is_on_rows: bool,
    group: Option<u32>,
    fields: &[PivotFieldId],
) -> Vec<PivotCellItem> {
    let Some(line) = group else {
        return Vec::new();
    };
    let items = cache.group_items(is_on_rows, line).into_iter();
    items
        .zip(fields)
        .map(|((_, item), field_id)| PivotCellItem {
            field_id: field_id.clone(),
            item: item.clone(),
        })
        .collect()
}
