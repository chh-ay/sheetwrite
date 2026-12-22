use super::{DaxFormula, ModelName};
use crate::moved_cells::FollowsCells;
use crate::object::id::ObjectId;
use crate::record::record;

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

impl FollowsCells for Measure {}
