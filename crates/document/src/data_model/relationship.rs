use super::ModelColumn;
use crate::document::ids::ObjectId;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::record;
use crate::sheet::tabs::Tabs;

record! {
    /// Many rows with the same foreign key belong to the one row that has it
    /// as its primary key. It stays when a table or column is removed, so that
    /// undoing the removal brings it back to life.
    Relationship {
        id: ObjectId = "id",
        foreign_key: ModelColumn = "foreignKey",
        primary_key: ModelColumn = "primaryKey",
        /// Used only where a measure asks for it with `USERELATIONSHIP`.
        is_inactive: bool = "inactive",
    }
}

impl FollowsCells for Relationship {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
