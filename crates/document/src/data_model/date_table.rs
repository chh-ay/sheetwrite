use crate::column_id::ColumnId;
use crate::moved_cells::FollowsCells;
use crate::object::id::ObjectId;
use crate::record::record;

record! {
    /// Excel's "Mark as Date Table": a filter on the column replaces every
    /// other filter on the table. A table has at most one, so its id is the
    /// id of the mark.
    DateTable {
        id: ObjectId = "tableId",
        column_id: ColumnId = "columnId",
    }
}

impl FollowsCells for DateTable {}
