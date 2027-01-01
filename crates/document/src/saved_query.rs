//! A query that a workbook can refresh: where its rows come from, what is done
//! with them, and the table that shows the result.

mod condition;
mod locator;
mod source;
mod step;

pub use condition::QueryComparison;
pub use condition::QueryCondition;
pub use condition::QueryConditions;
pub use condition::QueryFilter;
pub use condition::QueryOperator;
pub use condition::QueryTextSearch;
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
pub use step::QueryStepId;
pub use step::QuerySteps;
pub use step::QuerySummary;
pub use step::QueryTypeChange;
pub use step::QueryUnpivot;
pub use step::SavedQueryStep;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::Axis;

use crate::column_id::{is_a_name, ColumnId, ColumnName};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, checked_text, record};
use crate::sheet_cell::SheetCell;
use crate::tabs::Tabs;

checked_text! {
    /// Two queries of a workbook have different names, also without case.
    QueryName: is_a_name
}

checked_text! {
    QueryTableName: is_a_name
}

record! {
    QueryOutputColumn {
        /// In the result. The header of the table's column can be another one.
        name: ColumnName = "name",
        column_id: ColumnId = "columnId",
    }
}

checked_list! {
    QueryOutputColumns of QueryOutputColumn, up to usize_from_u32(Axis::Column.length())
}

record! {
    /// The first refresh creates the table. From then on, the table's own place
    /// counts, and the name and start cell only if it is removed.
    QueryOutput {
        table_id: ObjectId = "tableId",
        table_name: QueryTableName = "tableName",
        start_cell: SheetCell = "startCell",
        /// Those of the table that the last refresh wrote. The others are a person's own.
        columns: Option<QueryOutputColumns> = "columns",
    }
}

record! {
    SavedQuery changed by field {
        id: ObjectId = "id",
        name: QueryName = "name",
        source: QuerySource = "source",
        steps: QuerySteps = "steps",
        /// `None` for a query that only others join.
        output: Option<QueryOutput> = "output",
    }
}

impl SavedQuery {
    /// The most that one workbook holds.
    pub const COUNT_MAX: usize = 1_024;

    /// Whether it names other columns of its table than `before` did. Only a refresh may do that:
    /// it overwrites the columns that are named, and the others are a person's own.
    pub(crate) fn names_other_columns(&self, before: Option<&Self>) -> bool {
        let Some(output) = &self.output else {
            return false;
        };
        let known = before
            .and_then(|query| query.output.as_ref())
            .filter(|own| own.table_id == output.table_id);

        output.columns.as_ref() != known.and_then(|own| own.columns.as_ref())
    }

    pub fn joined_query_ids(&self) -> impl Iterator<Item = &ObjectId> {
        let steps = self.steps.as_slice().iter();
        steps.filter_map(|entry| match &entry.step {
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
    const PLACE_FIELDS: &'static [&'static str] = &[];

    /// Without the sheet it loads to, the query stays and loads nowhere.
    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        match &self.output {
            Some(output) if tabs.tab(&output.start_cell.sheet_id).is_none() => {
                WithoutMissingSheets::OnMissingSheet {
                    sheet_id: output.start_cell.sheet_id.clone(),
                    left: Some(Self {
                        output: None,
                        ..self.clone()
                    }),
                }
            }
            Some(_) | None => WithoutMissingSheets::Same,
        }
    }

    fn after_move(&self, _scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let Some(output) = &self.output else {
            return AfterMove::Same;
        };

        let start_cell = moved.follow_cell(&output.start_cell);
        if start_cell == output.start_cell {
            return AfterMove::Same;
        }

        let moved_output = Some(QueryOutput {
            start_cell,
            ..output.clone()
        });

        AfterMove::Changed {
            on_own_sheet: Some(Self {
                output: moved_output,
                ..self.clone()
            }),
            on_target_sheet: None,
        }
    }
}

#[cfg(test)]
mod tests;
