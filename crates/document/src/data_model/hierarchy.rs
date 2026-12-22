use std::collections::BTreeSet;

use super::ModelName;
use crate::column_id::ColumnId;
use crate::moved_cells::FollowsCells;
use crate::object::id::ObjectId;
use crate::record::{checked_list, record};

const LEVEL_COUNT_MAX: usize = 64;

checked_list! {
    /// Outermost first, each column once.
    HierarchyLevels of ColumnId, up to LEVEL_COUNT_MAX, if |levels: &[ColumnId]| {
        let different: BTreeSet<_> = levels.iter().collect();

        !levels.is_empty() && different.len() == levels.len()
    }
}

record! {
    /// A pivot takes its levels as fields in one go. A level whose column is
    /// gone is skipped.
    Hierarchy {
        id: ObjectId = "id",
        name: ModelName = "name",
        table_id: ObjectId = "tableId",
        levels: HierarchyLevels = "levels",
    }
}

impl FollowsCells for Hierarchy {}
