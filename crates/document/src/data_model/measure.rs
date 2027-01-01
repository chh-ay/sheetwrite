use super::{DaxFormula, ModelName};
use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::tabs::Tabs;

record! {
    /// Calculated for each cell of a pivot, with the filters of that cell.
    Measure changed by field {
        id: ObjectId = "id",
        name: ModelName = "name",
        /// Only the table that lists it: it can read every table.
        table_id: ObjectId = "tableId",
        formula: DaxFormula = "formula",
        /// Among all measures, by the rule of a calculated column's position.
        position: u32 = "position",
    }
}

impl FollowsCells for Measure {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
