use super::{DaxFormula, ModelName};
use crate::record::record;
use crate::sheet_object_id::SheetObjectId;

record! {
    /// Calculated for each cell of a pivot, with the filters of that cell.
    Measure {
        id: SheetObjectId = "id",
        name: ModelName = "name",
        /// Only the table that lists it: it can read every table.
        table_id: SheetObjectId = "tableId",
        formula: DaxFormula = "formula",
    }
}
