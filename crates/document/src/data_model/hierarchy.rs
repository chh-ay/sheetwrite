use super::ModelName;
use crate::address::column_id::ColumnId;
use crate::document::ids::ObjectId;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::repeats::first_repeat;
use crate::record::{checked_list, record};
use crate::sheet::tabs::Tabs;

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
