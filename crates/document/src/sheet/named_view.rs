use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Col;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use crate::address::column_id::ColumnId;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::short_text::ShortText;
use crate::record::sorted_positions::are_different;
use crate::record::{checked_list, one_of, record};
use crate::sheet::tabs::Tabs;
use crate::table::filter_condition::FilterCondition;
use crate::table::sort_keys::column_after_shift;
use crate::table::sort_keys::insert_by_column;
use crate::table::sort_keys::SortKeys;
use crate::table::sort_keys::TableSortKeys;

const FILTERS_MAX: usize = 1_024;

record! {
    /// A way to look at a sheet that somebody saved by name, as a sheet view in
    /// Excel. Who shows it sorts and filters without changing what others see;
    /// the cells are the same for everybody.
    NamedView {
        id: ObjectId = "id",
        name: ShortText = "name",
        filters: ViewFilters = "filters",
    }
}

checked_list! {
    /// At most one for the sheet and one for each table.
    ViewFilters of ViewFilter, up to FILTERS_MAX, if filter_different_cells
}

one_of! {
    /// The conditions and the order that a view has instead of the sheet's.
    ViewFilter {
        Sheet(SheetViewFilter) = "sheet",
        Table(TableViewFilter) = "table",
    }
}

record! {
    /// For the rows below the sheet's filter buttons, or all rows without them.
    SheetViewFilter {
        conditions: SheetConditions = "conditions",
        sort_keys: SortKeys = "sortKeys",
    }
}

checked_list! {
    /// From left to right.
    #[derive(Default)]
    SheetConditions of SheetCondition, up to usize_from_u32(Axis::Column.length()), if are_in_order
}

record! {
    SheetCondition {
        column: Col = "column",
        condition: FilterCondition = "condition",
    }
}

record! {
    /// Without effect while the workbook has no such table, or the table no such
    /// column, so an undo that brings them back needs nothing here.
    TableViewFilter {
        table_id: ObjectId = "tableId",
        conditions: TableConditions = "conditions",
        sort_keys: TableSortKeys = "sortKeys",
    }
}

checked_list! {
    #[derive(Default)]
    TableConditions of TableCondition, up to usize_from_u32(Axis::Column.length()), if have_own_columns
}

record! {
    TableCondition {
        column_id: ColumnId = "columnId",
        condition: FilterCondition = "condition",
    }
}

fn filter_different_cells(filters: &[ViewFilter]) -> bool {
    let table_of = |position: usize| match filters.get(position) {
        Some(ViewFilter::Table(filter)) => Some(&filter.table_id),
        Some(ViewFilter::Sheet(_)) | None => None,
    };

    are_different(filters.len(), &|one, other| {
        table_of(one).cmp(&table_of(other))
    })
}

fn are_in_order(conditions: &[SheetCondition]) -> bool {
    conditions.is_sorted_by(|before, condition| before.column < condition.column)
}

fn have_own_columns(conditions: &[TableCondition]) -> bool {
    let column_of = |position: usize| conditions.get(position).map(|one| &one.column_id);

    are_different(conditions.len(), &|one, other| {
        column_of(one).cmp(&column_of(other))
    })
}

impl FollowsCells for NamedView {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    /// Only columns of the sheet have a place to follow; a table finds its own.
    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let columns = match (scope, moved.shift_on_sheet()) {
            (ObjectScope::Sheet(own_sheet_id), Some((sheet_id, Shift::Lines(lines))))
                if own_sheet_id == sheet_id && lines.axis() == Axis::Column =>
            {
                lines
            }
            _ => return AfterMove::Same,
        };

        let filters = self.filters.as_slice().iter();
        let after = Self {
            filters: ViewFilters(filters.map(|filter| filter.after_shift(columns)).collect()),
            ..self.clone()
        };
        if after == *self {
            return AfterMove::Same;
        }

        AfterMove::Changed {
            on_own_sheet: Some(after),
            on_target_sheet: None,
        }
    }
}

impl ViewFilter {
    fn after_shift(&self, columns: LineShift) -> Self {
        let Self::Sheet(filter) = self else {
            return self.clone();
        };

        let mut conditions = Vec::with_capacity(filter.conditions.as_slice().len());
        for own in filter.conditions.as_slice() {
            if let Some(column) = column_after_shift(own.column, columns, None) {
                let condition = SheetCondition {
                    column,
                    ..own.clone()
                };
                insert_by_column(&mut conditions, condition, |one| one.column);
            }
        }

        Self::Sheet(SheetViewFilter {
            conditions: SheetConditions(conditions),
            sort_keys: filter.sort_keys.after_shift(columns, None),
        })
    }
}

#[cfg(test)]
mod tests;
