use std::collections::BTreeSet;

use super::ModelName;
use crate::column_id::ColumnId;
use crate::record::{checked_list, record};
use crate::sheet_object_id::SheetObjectId;

const LEVEL_COUNT_MAX: usize = 64;

checked_list! {
    /// Outermost first, each column once.
    HierarchyLevels of ColumnId: |levels: &[ColumnId]| {
        let different: BTreeSet<_> = levels.iter().collect();

        (1..=LEVEL_COUNT_MAX).contains(&levels.len()) && different.len() == levels.len()
    }
}

record! {
    /// A pivot takes its levels as fields in one go. A level whose column is
    /// gone is skipped.
    Hierarchy {
        id: SheetObjectId = "id",
        name: ModelName = "name",
        table_id: SheetObjectId = "tableId",
        levels: HierarchyLevels = "levels",
    }
}
