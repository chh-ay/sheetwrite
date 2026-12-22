//! A query that a workbook can refresh: where its rows come from, what is done
//! with them, and the table that shows the result.

mod condition;
mod locator;
mod source;
mod step;

pub use condition::{
    QueryComparison, QueryCondition, QueryConditions, QueryOperator, QueryTextSearch, QueryValue,
};
pub use locator::PublicLocator;
pub use source::{
    CsvSource, Delimiter, HostSource, JsonSource, QueryColumn, QueryColumnType, QueryColumns,
    QuerySource, RecordPath, SourceId,
};
pub use step::{
    Chosen, NewQueryColumn, QueryAggregate, QueryAggregates, QueryColumnIds, QueryGrouping,
    QueryJoin, QueryJoinKey, QueryJoinKeys, QueryJoinKind, QueryRename, QueryRenames, QueryStep,
    QuerySteps, QuerySummary, QueryTypeChange, QueryUnpivot,
};

use sheetwrite_base::CellPos;

use crate::change::SheetId;
use crate::column_id::is_a_name;
use crate::record::{checked_text, record};
use crate::sheet_object_id::SheetObjectId;

checked_text! {
    /// Two queries of a workbook have different names, also without case.
    QueryName: is_a_name
}

checked_text! {
    QueryTableName: is_a_name
}

record! {
    QueryStartCell {
        sheet_id: SheetId = "sheetId",
        cell: CellPos = "cell",
    }
}

record! {
    /// The first refresh creates the table. From then on, the table's own place
    /// counts, and the name and start cell only if it is removed.
    QueryOutput {
        table_id: SheetObjectId = "tableId",
        table_name: QueryTableName = "tableName",
        start_cell: QueryStartCell = "startCell",
    }
}

record! {
    SavedQuery {
        id: SheetObjectId = "id",
        name: QueryName = "name",
        source: QuerySource = "source",
        steps: QuerySteps = "steps",
        /// `None` for a query that only others join.
        output: Option<QueryOutput> = "output",
    }
}

impl SavedQuery {
    pub fn joined_query_ids(&self) -> impl Iterator<Item = &SheetObjectId> {
        self.steps.as_slice().iter().filter_map(|step| match step {
            QueryStep::Join(join) => Some(&join.query_id),
            QueryStep::Filter(_)
            | QueryStep::Select(_)
            | QueryStep::Rename(_)
            | QueryStep::ChangeType(_)
            | QueryStep::Group(_)
            | QueryStep::Unpivot(_) => None,
        })
    }
}

#[cfg(test)]
mod tests;
