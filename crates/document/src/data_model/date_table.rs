use crate::column_id::ColumnId;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::tabs::Tabs;

record! {
    /// Excel's "Mark as Date Table": a filter on the column replaces every
    /// other filter on the table. A table has at most one, so its id is the
    /// id of the mark.
    DateTable changed by field {
        id: ObjectId = "tableId",
        column_id: ColumnId = "columnId",
    }
}

impl FollowsCells for DateTable {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
