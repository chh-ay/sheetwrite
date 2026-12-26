//! A table that groups and totals the rows of a source.

mod field;
mod filter;
mod group;
mod layout;
mod problem;
mod value;

pub use field::ColumnOffset;
pub use field::OneOrMorePivotItems;
pub use field::PivotCalculation;
pub use field::PivotField;
pub use field::PivotFieldId;
pub use field::PivotFieldSource;
pub use field::PivotFields;
pub use field::PivotFormula;
pub use field::PivotItemChoice;
pub use field::PivotItemName;
pub use field::PivotItemNames;
pub use field::PivotItems;
pub use filter::PivotDateSpan;
pub use filter::PivotLabel;
pub use filter::PivotLabelFilter;
pub use filter::PivotLabelRange;
pub use filter::PivotNumberRange;
pub use filter::PivotRank;
pub use filter::PivotRankAmount;
pub use filter::PivotRankUnit;
pub use filter::PivotValueCondition;
pub use filter::PivotValueFilter;
pub use filter::WholeDate;
pub use group::GroupedDayCount;
pub use group::PivotDateGroups;
pub use group::PivotDatePart;
pub use group::PivotGroup;
pub use group::PivotGroupWidth;
pub use group::PivotGrouping;
pub use group::PivotNamedGroup;
pub use group::PivotNamedGroups;
pub use group::PivotNumberGroups;
pub use layout::PivotAxisPosition;
pub use layout::PivotFieldLayout;
pub use layout::PivotFieldSubtotals;
pub use layout::PivotForm;
pub use layout::PivotIndent;
pub use layout::PivotLayout;
pub use layout::PivotOwnText;
pub use layout::PivotSort;
pub use layout::PivotStyle;
pub use layout::PivotSubtotals;
pub use layout::PivotValueSort;
pub use problem::PivotProblem;
pub use value::ComparedPivotItem;
pub use value::PivotAggregation;
pub use value::PivotBaseItem;
pub use value::PivotComparison;
pub use value::PivotFieldSummary;
pub use value::PivotShownAs;
pub use value::PivotValue;
pub use value::PivotValueIndex;
pub use value::PivotValueSource;
pub use value::PivotValues;

use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;

use crate::address::column_id::is_a_name;
use crate::address::sheet_area::SheetArea;
use crate::cells::sheet_cell::SheetCell;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::edit::chosen::Chosen;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::{checked_list, checked_text, one_of, record};
use crate::sheet::tabs::Tabs;

pub(crate) const AXIS_FIELD_COUNT_MAX: usize = 256;

checked_text! {
    /// Any text: the name of a column can hold a line break.
    PivotCaption: is_a_name
}

checked_list! {
    /// Outermost first.
    PivotAxis of PivotFieldId, up to AXIS_FIELD_COUNT_MAX
}

one_of! {
    PivotSource {
        /// The first row names the columns.
        Cells(SheetArea) = "cells",
        Table(ObjectId) = "tableId",
        /// The data model, seen from this table: the others are reached over
        /// relationships from many rows to one.
        Model(ObjectId) = "modelTableId",
        /// Its cells were deleted.
        Broken(Chosen) = "broken",
    }
}

record! {
    Pivot {
        id: ObjectId = "id",
        name: PivotCaption = "name",
        source: PivotSource = "source",
        /// Its output goes to the right and down from here.
        start_cell: SheetCell = "startCell",
        fields: PivotFields = "fields",
        rows: PivotAxis = "rows",
        columns: PivotAxis = "columns",
        values: PivotValues = "values",
        layout: Box<PivotLayout> = "layout",
        /// `None` is Excel's `PivotStyleLight16`.
        style: Option<PivotStyle> = "style",
    }
}

impl FollowsCells for Pivot {
    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        let own_sheet_id = &self.start_cell.sheet_id;
        if tabs.tab(own_sheet_id).is_none() {
            return WithoutMissingSheets::OnMissingSheet {
                sheet_id: own_sheet_id.clone(),
                left: None,
            };
        }

        match &self.source {
            PivotSource::Cells(cells) if tabs.tab(&cells.sheet_id).is_none() => {
                WithoutMissingSheets::Changed(Self {
                    source: PivotSource::Broken(Chosen),
                    ..self.clone()
                })
            }
            PivotSource::Cells(_)
            | PivotSource::Table(_)
            | PivotSource::Model(_)
            | PivotSource::Broken(_) => WithoutMissingSheets::Same,
        }
    }

    fn after_move(&self, _scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let start_cell = moved.follow_cell(&self.start_cell);
        let source = self.source_after(moved);
        if source.is_none() && start_cell == self.start_cell {
            return AfterMove::Same;
        }

        let mut after = self.clone();
        after.start_cell = start_cell;
        if let Some((new_source, new_fields)) = source {
            after.source = new_source;
            after.fields = new_fields.unwrap_or(after.fields);
        }

        AfterMove::Changed {
            on_own_sheet: Some(after),
            on_target_sheet: None,
        }
    }
}

type SourceAndFields = (PivotSource, Option<PivotFields>);

impl Pivot {
    /// The source and, if their columns moved in it, the fields. `None` when
    /// both stay as they are.
    fn source_after(&self, moved: &MovedCells<'_>) -> Option<SourceAndFields> {
        let PivotSource::Cells(cells) = &self.source else {
            return None;
        };

        let Some(new_cells) = moved.follow_reference(cells) else {
            return Some((PivotSource::Broken(Chosen), None));
        };

        let new_fields = self.fields.with_sources(|source| {
            let PivotFieldSource::CellsColumn(offset) = source else {
                return None;
            };

            let new_offset = offset_after(*offset, cells, &new_cells, moved);
            (new_offset != Some(*offset)).then(|| {
                new_offset.map_or(
                    PivotFieldSource::MissingColumn(Chosen),
                    PivotFieldSource::CellsColumn,
                )
            })
        });

        (new_fields.is_some() || new_cells != *cells)
            .then_some((PivotSource::Cells(new_cells), new_fields))
    }
}

/// `None` when the column is gone. One that was cut out of a source which stays
/// where it is keeps its place there, though it is empty now.
fn offset_after(
    offset: ColumnOffset,
    cells: &SheetArea,
    new_cells: &SheetArea,
    moved: &MovedCells<'_>,
) -> Option<ColumnOffset> {
    let (first, last) = (cells.area.first(), cells.area.last());
    let column = Col::new(first.col.index() + u32::from(offset.get()))?;
    let in_column = |cell: CellPos| CellPos {
        col: column,
        ..cell
    };

    let column_cells = SheetArea {
        sheet_id: cells.sheet_id.clone(),
        area: Area::new(in_column(first), in_column(last)),
    };

    let new_column = moved.follow_reference(&column_cells);
    let inside = new_column.filter(|column| {
        column.sheet_id == new_cells.sheet_id && new_cells.area.covers(column.area)
    });

    match inside {
        Some(column) => {
            let distance = column.area.first().col.index() - new_cells.area.first().col.index();
            ColumnOffset::new(u16::try_from(distance).ok()?)
        }
        None if new_cells == cells && moved.is_cut() => Some(offset),
        None => None,
    }
}

pub(crate) mod slicer;
#[cfg(test)]
mod tests;

pub use slicer::ItemsWithoutData;
pub use slicer::Slicer;
pub use slicer::SlicerColumnCount;
pub use slicer::SlicerConnection;
pub use slicer::SlicerConnections;
pub use slicer::Timeline;
pub use slicer::TimelineLevel;
