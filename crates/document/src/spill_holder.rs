use sheetwrite_base::{Area, CellPos};

use crate::ids::{ObjectId, ObjectScope};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::record;
use crate::tabs::Tabs;

record! {
    /// The formula in the cell holds the cells it spills into, although another
    /// spill that wants them would come first. Two on one cell mean what one does,
    /// and one on a cell that doesn't spill means nothing.
    SpillHolder changed by field {
        id: ObjectId = "id",
        cell: CellPos = "cell",
    }
}

impl FollowsCells for SpillHolder {
    const PLACE_FIELDS: &'static [&'static str] = &["cell"];

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }

    fn after_move(&self, scope: &ObjectScope, moved: &MovedCells<'_>) -> AfterMove<Self> {
        moved
            .follow_whole(scope, Area::new(self.cell, self.cell))
            .map(|area| Self {
                cell: area.first(),
                ..self.clone()
            })
    }
}
