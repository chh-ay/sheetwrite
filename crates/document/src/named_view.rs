use sheetwrite_base::{Axis, Col, LineShift, Shift};

use crate::column_id::ColumnId;
use crate::filter::FilterCondition;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, one_of, record};
use crate::short_text::ShortText;
use crate::sort_keys::{column_after_shift, insert_by_column, SortBy, SortKeys, KEYS_MAX};
use crate::sorted_positions::are_different;
use crate::tabs::Tabs;

const FILTERS_MAX: usize = 1_024;
const COLUMNS_MAX: usize = 16_384;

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
    SheetConditions of SheetCondition, up to COLUMNS_MAX, if are_in_order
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
    TableConditions of TableCondition, up to COLUMNS_MAX, if have_own_columns
}

record! {
    TableCondition {
        column_id: ColumnId = "columnId",
        condition: FilterCondition = "condition",
    }
}

checked_list! {
    /// The first key decides, the next ones order what it leaves equal.
    #[derive(Default)]
    TableSortKeys of TableSortKey, up to KEYS_MAX, if are_different_keys
}

record! {
    TableSortKey {
        column_id: ColumnId = "columnId",
        by: SortBy = "by",
        /// Largest first, or the cells with the colour last.
        is_descending: bool = "isDescending",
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

/// Colours of one column can each have a key; values only one.
fn are_different_keys(keys: &[TableSortKey]) -> bool {
    keys.iter().enumerate().all(|(index, key)| {
        keys[..index]
            .iter()
            .all(|before| (&before.column_id, &before.by) != (&key.column_id, &key.by))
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
