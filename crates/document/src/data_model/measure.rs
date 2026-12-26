use super::{DaxFormula, ModelName};
use crate::document::ids::ObjectId;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::record;
use crate::sheet::tabs::Tabs;

record! {
    /// Calculated for each cell of a pivot, with the filters of that cell.
    Measure {
        id: ObjectId = "id",
        name: ModelName = "name",
        /// Only the table that lists it: it can read every table.
        table_id: ObjectId = "tableId",
        formula: DaxFormula = "formula",
    }
}

impl FollowsCells for Measure {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
