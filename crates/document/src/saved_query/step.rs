use super::condition::QueryFilter;
use super::source::{QueryColumnType, COLUMN_COUNT_MAX};
use crate::chosen::Chosen;
use crate::column_id::{is_a_name, ColumnId, ColumnName};
use crate::ids::ObjectId;
use crate::record::{checked_list, checked_text, choice, one_of, record, ById, Keyed, ListOrder};

checked_list! {
    QueryColumnIds of ColumnId, up to COLUMN_COUNT_MAX
}

checked_list! {
    QueryRenames of QueryRename, up to COLUMN_COUNT_MAX
}

checked_list! {
    QueryJoinKeys of QueryJoinKey, up to COLUMN_COUNT_MAX
}

checked_list! {
    QueryAggregates of QueryAggregate, up to COLUMN_COUNT_MAX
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

choice! {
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

impl QueryJoinKind {
    /// Whether the result has the left columns.
    #[must_use]
    pub const fn keeps_left(self) -> bool {
        !matches!(self, Self::RightSemi | Self::RightAnti)
    }

    #[must_use]
    pub const fn keeps_right(self) -> bool {
        !matches!(self, Self::LeftSemi | Self::LeftAnti)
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
        query_id: ObjectId = "queryId",
        kind: QueryJoinKind = "kind",
        keys: QueryJoinKeys = "keys",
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
        Filter(QueryFilter) = "filter",
        Rename(QueryRenames) = "rename",
        ChangeType(QueryTypeChange) = "changeType",
        Join(QueryJoin) = "join",
        Group(QueryGrouping) = "group",
        Unpivot(QueryUnpivot) = "unpivot",
    }
}

checked_text! {
    /// Its own in the query. It stays when steps are added, moved or removed.
    QueryStepId: is_a_name
}

record! {
    SavedQueryStep {
        id: QueryStepId = "id",
        order: ListOrder = "order",
        step: QueryStep = "step",
    }
}

/// In the order they run. The query engine checks that the columns exist.
pub type QuerySteps = ById<SavedQueryStep>;

impl Keyed for SavedQueryStep {
    type Key = QueryStepId;

    const COUNT_MAX: usize = 256;

    fn key(&self) -> &QueryStepId {
        &self.id
    }

    fn order(&self) -> Option<ListOrder> {
        Some(self.order)
    }
}

impl QuerySteps {
    /// Of a query that is made as a whole. `None` for too many.
    #[must_use]
    pub fn in_this_order(steps: Vec<QueryStep>) -> Option<Self> {
        let entries = (0..).zip(steps).map(|(index, step)| {
            Some(SavedQueryStep {
                id: QueryStepId::new(&(index + 1).to_string())?,
                order: ListOrder::nth(index),
                step,
            })
        });

        Self::new(entries.collect::<Option<_>>()?)
    }
}
