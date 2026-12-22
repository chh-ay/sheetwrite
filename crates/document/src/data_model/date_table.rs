use crate::column_id::ColumnId;
use crate::record::record;
use crate::sheet_object_id::SheetObjectId;

record! {
    /// Excel's "Mark as Date Table": a filter on the column replaces every
    /// other filter on the table. A table has at most one, so its id is the
    /// id of the mark.
    DateTable {
        id: SheetObjectId = "tableId",
        column_id: ColumnId = "columnId",
    }
}
