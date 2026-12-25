use super::ModelColumn;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::tabs::Tabs;

record! {
    /// Many rows with the same foreign key belong to the one row that has it
    /// as its primary key. It stays when a table or column is removed, so that
    /// undoing the removal brings it back to life.
    Relationship changed by field {
        id: ObjectId = "id",
        foreign_key: ModelColumn = "foreignKey",
        primary_key: ModelColumn = "primaryKey",
        /// Used only where a measure asks for it with `USERELATIONSHIP`.
        is_inactive: bool = "inactive",
    }
}

impl FollowsCells for Relationship {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
