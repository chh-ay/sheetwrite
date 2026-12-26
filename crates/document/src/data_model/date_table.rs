use crate::address::column_id::ColumnId;
use crate::document::ids::ObjectId;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::record;
use crate::sheet::tabs::Tabs;

record! {
    /// Excel's "Mark as Date Table": a filter on the column replaces every
    /// other filter on the table. A table has at most one, so its id is the
    /// id of the mark.
    DateTable {
        id: ObjectId = "tableId",
        column_id: ColumnId = "columnId",
    }
}

impl FollowsCells for DateTable {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
