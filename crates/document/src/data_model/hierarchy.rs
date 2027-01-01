use super::ModelName;
use crate::column_id::ColumnId;
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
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
    Hierarchy changed by field {
        id: ObjectId = "id",
        name: ModelName = "name",
        table_id: ObjectId = "tableId",
        levels: HierarchyLevels = "levels",
    }
}

impl FollowsCells for Hierarchy {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
