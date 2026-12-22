use super::condition::QueryCondition;
use super::source::{QueryColumnType, COLUMN_COUNT_MAX};
use crate::column_id::{ColumnId, ColumnName};
use crate::record::{checked_list, one_of, record, words, Input, Record};
use crate::sheet_object_id::SheetObjectId;

const STEP_COUNT_MAX: usize = 256;

checked_list! {
    QueryColumnIds of ColumnId: |ids: &[ColumnId]| ids.len() <= COLUMN_COUNT_MAX
}

checked_list! {
    QueryRenames of QueryRename: |renames: &[QueryRename]| renames.len() <= COLUMN_COUNT_MAX
}

checked_list! {
    QueryJoinKeys of QueryJoinKey: |keys: &[QueryJoinKey]| keys.len() <= COLUMN_COUNT_MAX
}

checked_list! {
    QueryAggregates of QueryAggregate: |aggregates: &[QueryAggregate]| {
        aggregates.len() <= COLUMN_COUNT_MAX
    }
}

record! {
    QueryRename {
        column_id: ColumnId = "columnId",
        name: ColumnName = "name",
    }
}

record! {
    QueryTypeChange {
        column_id: ColumnId = "columnId",
        column_type: QueryColumnType = "type",
        /// Also for errors that the column already had. Otherwise they stay.
        turns_errors_into_null: bool = "turnsErrorsIntoNull",
    }
}

words! {
    QueryJoinKind {
        Inner = "inner",
        Left = "left",
        Right = "right",
        Full = "full",
        /// The left rows that have a match, with the left columns only.
        LeftSemi = "leftSemi",
        RightSemi = "rightSemi",
        /// The left rows without a match, with the left columns only.
        LeftAnti = "leftAnti",
        RightAnti = "rightAnti",
    }
}

record! {
    QueryJoinKey {
        left_column_id: ColumnId = "leftColumnId",
        right_column_id: ColumnId = "rightColumnId",
    }
}

record! {
    /// This query is the left side. Null matches null.
    QueryJoin {
        query_id: SheetObjectId = "queryId",
        kind: QueryJoinKind = "kind",
        keys: QueryJoinKeys = "keys",
    }
}

/// Written as `true`, for a choice that needs no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen;

impl Record for Chosen {
    fn read(input: &mut Input<'_, '_>) -> Self {
        if !bool::read(input) {
            input.refuse();
        }

        Self
    }

    fn write(&self, out: &mut String) {
        out.push_str("true");
    }
}

one_of! {
    /// What a group shows of its rows.
    QuerySummary {
        RowCount(Chosen) = "rowCount",
        /// How many values are not null.
        ValueCount(ColumnId) = "valueCount",
        Sum(ColumnId) = "sum",
        Average(ColumnId) = "average",
        Min(ColumnId) = "min",
        Max(ColumnId) = "max",
    }
}

record! {
    QueryAggregate {
        id: ColumnId = "id",
        name: ColumnName = "name",
        summary: QuerySummary = "summary",
    }
}

record! {
    QueryGrouping {
        key_column_ids: QueryColumnIds = "keyColumnIds",
        aggregates: QueryAggregates = "aggregates",
    }
}

record! {
    NewQueryColumn {
        id: ColumnId = "id",
        name: ColumnName = "name",
    }
}

record! {
    /// Turns columns into rows: one row for each value, with the name of the
    /// column it came from.
    QueryUnpivot {
        column_ids: QueryColumnIds = "columnIds",
        name_column: NewQueryColumn = "nameColumn",
        value_column: NewQueryColumn = "valueColumn",
    }
}

one_of! {
    QueryStep {
        Select(QueryColumnIds) = "select",
        Filter(QueryCondition) = "filter",
        Rename(QueryRenames) = "rename",
        ChangeType(QueryTypeChange) = "changeType",
        Join(QueryJoin) = "join",
        Group(QueryGrouping) = "group",
        Unpivot(QueryUnpivot) = "unpivot",
    }
}

checked_list! {
    /// In the order they run. The query engine checks that the columns exist.
    QuerySteps of QueryStep: |steps: &[QueryStep]| {
        let has_readable_conditions = steps.iter().all(|step| {
            !matches!(step, QueryStep::Filter(condition) if !condition.fits_in_a_file())
        });

        steps.len() <= STEP_COUNT_MAX && has_readable_conditions
    }
}
