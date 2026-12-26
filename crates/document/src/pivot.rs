//! A table that groups and totals the rows of a source.

mod field;
mod filter;
mod group;
mod layout;
mod problem;
mod value;

pub use field::PivotCalculation;
pub use field::PivotCollapsedItems;
pub use field::PivotField;
pub use field::PivotFieldChange;
pub use field::PivotFieldId;
pub use field::PivotFieldSource;
pub use field::PivotFields;
pub use field::PivotFieldsPatch;
pub use field::PivotFormula;
pub use field::PivotItemName;
pub use field::PivotItemNames;
pub use field::PivotItems;
pub use field::PivotSheetColumn;
pub use filter::PivotDateSpan;
pub use filter::PivotFieldFilter;
pub use filter::PivotFieldFilterChange;
pub use filter::PivotFilters;
pub use filter::PivotFiltersPatch;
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
pub use value::PivotValueChange;
pub use value::PivotValueId;
pub use value::PivotValueSource;
pub use value::PivotValues;
pub use value::PivotValuesPatch;

use sheetwrite_base::{Area, CellPos};

use crate::chosen::Chosen;
use crate::column_id::is_a_name;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, checked_text, one_of, record};
use crate::sheet_area::SheetArea;
use crate::sheet_cell::SheetCell;
use crate::tabs::Tabs;

pub(crate) const AXIS_FIELD_COUNT_MAX: usize = 256;

checked_text! {
    /// Any text: the name of a column can hold a line break.
    PivotCaption: is_a_name
}

checked_list! {
    /// Outermost first.
    PivotAxis of PivotFieldId, up to AXIS_FIELD_COUNT_MAX
}

record! {
    /// One setting of the pivot, because a field stands on one of them only. If two people
    /// moved fields at the same time, one could stand on two otherwise.
    PivotAxes {
        /// Above the table, each on its own row. A filter of a field that isn't here filters
        /// without being shown.
        report_filters: PivotAxis = "reportFilters",
        rows: PivotAxis = "rows",
        columns: PivotAxis = "columns",
    }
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
    /// What Excel has switched on is named by what switching it off does.
    Pivot changed by field {
        id: ObjectId = "id",
        name: PivotCaption = "name",
        source: PivotSource = "source",
        /// Its output goes to the right and down from here.
        start_cell: SheetCell = "startCell",
        fields: PivotFields = "fields",
        filters: PivotFilters = "filters",
        axes: PivotAxes = "axes",
        values: PivotValues = "values",
        /// `None` is compact.
        form: Option<PivotForm> = "form",
        /// `None` shows them where the form does.
        subtotals: Option<PivotSubtotals> = "subtotals",
        repeats_labels: bool = "repeatsLabels",
        has_blank_line_after_items: bool = "blankLineAfterItems",
        /// `None` is 1.
        indent: Option<PivotIndent> = "indent",
        /// Each value has its own row in place of its own column.
        has_values_on_rows: bool = "valuesOnRows",
        /// `None` is innermost.
        values_position: Option<PivotAxisPosition> = "valuesPosition",
        hides_grand_total_row: bool = "hidesGrandTotalRow",
        hides_grand_total_column: bool = "hidesGrandTotalColumn",
        hides_field_headers: bool = "hidesFieldHeaders",
        hides_expand_buttons: bool = "hidesExpandButtons",
        row_header: Option<PivotOwnText> = "rowHeader",
        column_header: Option<PivotOwnText> = "columnHeader",
        /// In place of a value that has no data.
        empty_text: Option<PivotOwnText> = "emptyText",
        /// In place of an error.
        error_text: Option<PivotOwnText> = "errorText",
        /// Otherwise a refresh fits them to their content.
        keeps_column_widths: bool = "keepsColumnWidths",
        /// Otherwise a refresh keeps the formats that cells were given.
        resets_formats: bool = "resetsFormats",
        /// Otherwise a double click on a value lists the rows behind it.
        hides_details: bool = "hidesDetails",
        /// `None` is Excel's `PivotStyleLight16`.
        style: Option<PivotStyle> = "style",
    }
}

impl FollowsCells for Pivot {
    const PLACE_FIELDS: &'static [&'static str] = &["startCell"];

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
            let PivotFieldSource::CellsColumn(column) = source else {
                return None;
            };

            let new_column = column_after(column, cells, &new_cells, moved);
            (new_column.as_ref() != Some(column)).then(|| {
                new_column.map_or(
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
fn column_after(
    column: &PivotSheetColumn,
    cells: &SheetArea,
    new_cells: &SheetArea,
    moved: &MovedCells<'_>,
) -> Option<PivotSheetColumn> {
    let in_column = |cell: CellPos| CellPos {
        col: column.column,
        ..cell
    };
    let column_cells = SheetArea {
        sheet_id: column.sheet_id.clone(),
        area: Area::new(in_column(cells.area.first()), in_column(cells.area.last())),
    };

    let new_column = moved.follow_reference(&column_cells);
    let inside = new_column.filter(|column| {
        column.sheet_id == new_cells.sheet_id && new_cells.area.covers(column.area)
    });

    match inside {
        Some(SheetArea { sheet_id, area }) => Some(PivotSheetColumn {
            sheet_id,
            column: area.first().col,
        }),
        None if new_cells == cells && moved.is_cut() => Some(column.clone()),
        None => None,
    }
}

#[cfg(test)]
mod tests;
