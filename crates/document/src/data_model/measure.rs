use super::{DaxFormula, ModelName};
use crate::ids::ObjectId;
use crate::moved_cells::{FollowsCells, WithoutMissingSheets};
use crate::record::record;
use crate::tabs::Tabs;

record! {
    /// Calculated for each cell of a pivot, with the filters of that cell.
    Measure {
        id: ObjectId = "id",
        name: ModelName = "name",
        /// Only the table that lists it: it can read every table.
        table_id: ObjectId = "tableId",
        formula: DaxFormula = "formula",
        /// Among all measures, by the rule of a calculated column's position.
        position: u32 = "position",
    }
}

impl FollowsCells for Measure {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
