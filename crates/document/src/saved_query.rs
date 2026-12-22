//! A query that a workbook can refresh: where its rows come from, what is done
//! with them, and the table that shows the result.

mod condition;
mod locator;
mod source;
mod step;

pub use condition::QueryComparison;
pub use condition::QueryCondition;
pub use condition::QueryConditions;
pub use condition::QueryOperator;
pub use condition::QueryTextSearch;
pub use condition::QueryValue;
pub use locator::PublicLocator;
pub use source::CsvSource;
pub use source::Delimiter;
pub use source::HostSource;
pub use source::JsonSource;
pub use source::QueryColumn;
pub use source::QueryColumnType;
pub use source::QueryColumns;
pub use source::QuerySource;
pub use source::RecordPath;
pub use source::SourceId;
pub use step::Chosen;
pub use step::NewQueryColumn;
pub use step::QueryAggregate;
pub use step::QueryAggregates;
pub use step::QueryColumnIds;
pub use step::QueryGrouping;
pub use step::QueryJoin;
pub use step::QueryJoinKey;
pub use step::QueryJoinKeys;
pub use step::QueryJoinKind;
pub use step::QueryRename;
pub use step::QueryRenames;
pub use step::QueryStep;
pub use step::QuerySteps;
pub use step::QuerySummary;
pub use step::QueryTypeChange;
pub use step::QueryUnpivot;

use sheetwrite_base::{Area, CellPos};

use crate::change::SheetArea;
use crate::column_id::is_a_name;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells};
use crate::record::{checked_text, record};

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
        table_id: ObjectId = "tableId",
        table_name: QueryTableName = "tableName",
        start_cell: QueryStartCell = "startCell",
    }
}

record! {
    SavedQuery {
        id: ObjectId = "id",
        name: QueryName = "name",
        source: QuerySource = "source",
        steps: QuerySteps = "steps",
        /// `None` for a query that only others join.
        output: Option<QueryOutput> = "output",
    }
}

impl SavedQuery {
    pub fn joined_query_ids(&self) -> impl Iterator<Item = &ObjectId> {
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

impl FollowsCells for SavedQuery {
    fn after_move(&self, _scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let Some(output) = &self.output else {
            return AfterMove::Same;
        };

        let QueryStartCell { sheet_id, cell } = &output.start_cell;
        let start = SheetArea {
            sheet_id: sheet_id.clone(),
            area: Area::new(*cell, *cell),
        };

        // A start cell that is gone keeps its place: the table may still be
        // there without its first column, and the query must go on filling it.
        let Some(followed) = moved.follow_reference(&start) else {
            return AfterMove::Same;
        };

        if followed == start {
            return AfterMove::Same;
        }

        let start_cell = QueryStartCell {
            sheet_id: followed.sheet_id,
            cell: followed.area.first(),
        };

        AfterMove::Changed {
            on_own_sheet: Some(Self {
                output: Some(QueryOutput {
                    start_cell,
                    ..output.clone()
                }),
                ..self.clone()
            }),
            on_target_sheet: None,
        }
    }
}

#[cfg(test)]
mod tests;
