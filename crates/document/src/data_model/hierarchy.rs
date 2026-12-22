use super::ModelName;
use crate::column_id::ColumnId;
use crate::ids::ObjectId;
use crate::moved_cells::{FollowsCells, WithoutMissingSheets};
use crate::record::{checked_list, record};
use crate::repeats::first_repeat;
use crate::tabs::Tabs;

const LEVEL_COUNT_MAX: usize = 64;

checked_list! {
    /// Outermost first, each column once.
    HierarchyLevels of ColumnId, up to LEVEL_COUNT_MAX, if |levels: &[ColumnId]| {
        let repeat = first_repeat(levels.len(), &|one, other| levels[one].cmp(&levels[other]));

        !levels.is_empty() && repeat.is_none()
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

impl FollowsCells for Hierarchy {
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
