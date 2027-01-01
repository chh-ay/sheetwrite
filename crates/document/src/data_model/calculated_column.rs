use super::{DaxFormula, ModelName};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::tabs::Tabs;

record! {
    /// Calculated once for each row of its table.
    CalculatedColumn changed by field {
        id: ObjectId = "id",
        name: ModelName = "name",
        table_id: ObjectId = "tableId",
        formula: DaxFormula = "formula",
        /// Among the calculated columns of its table. Two people can give the
        /// same one; those are in the order of their ids.
        position: u32 = "position",
    }
}

impl FollowsCells for CalculatedColumn {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
