use super::{DaxFormula, ModelName};
use crate::record::record;
use crate::sheet_object_id::SheetObjectId;

record! {
    /// Calculated once for each row of its table.
    CalculatedColumn {
        id: SheetObjectId = "id",
        name: ModelName = "name",
        table_id: SheetObjectId = "tableId",
        formula: DaxFormula = "formula",
        /// Among the calculated columns of its table. Two people can give the
        /// same one; those are in the order of their ids.
        position: u32 = "position",
    }
}
