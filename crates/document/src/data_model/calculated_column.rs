use super::{DaxFormula, ModelName};
use crate::document::ids::ObjectId;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::record;
use crate::sheet::tabs::Tabs;

record! {
    /// Calculated once for each row of its table.
    CalculatedColumn {
        id: ObjectId = "id",
        name: ModelName = "name",
        table_id: ObjectId = "tableId",
        formula: DaxFormula = "formula",
        /// Among the calculated columns of its table. Two people can give the
        /// same one; those are in the order of their ids.
        position: u32 = "position",
    }
}

impl FollowsCells for CalculatedColumn {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
