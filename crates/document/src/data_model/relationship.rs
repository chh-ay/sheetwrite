use super::ModelColumn;
use crate::record::record;
use crate::sheet_object_id::SheetObjectId;

record! {
    /// Many rows with the same foreign key belong to the one row that has it
    /// as its primary key. It stays when a table or column is removed, so that
    /// undoing the removal brings it back to life.
    Relationship {
        id: SheetObjectId = "id",
        foreign_key: ModelColumn = "foreignKey",
        primary_key: ModelColumn = "primaryKey",
        /// Used only where a measure asks for it with `USERELATIONSHIP`.
        is_inactive: bool = "inactive",
    }
}
